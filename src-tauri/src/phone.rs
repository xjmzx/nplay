//! The Phone window: which albums are on a phone (nref
//! docs/device-sync-plan.md, step 8a). The phone is a folder the desktop opens
//! over the cable; on Linux GNOME does that under the runtime folder.
//!
//! nplay removes only what it put there. `.nplay.json` in the phone's music
//! folder lists that, written before the first byte of an album is copied. Each
//! file is copied under another name and renamed once whole, so a copy that was
//! cut off never looks like a track.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

const LIST: &str = ".nplay.json";
const KIND: &str = "nplay-phone";
const FORMAT: u32 = 1;
/// Ends the name of a file that isn't whole yet. Not an audio extension.
const PART: &str = ".nplay-part";
/// Never fill a phone to the brim.
const SPARE: u64 = 200 * 1024 * 1024;
pub const STOPPED: &str = "stopped";

/// One file of an album: where it goes inside the music folder, and its size.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Put {
    pub path: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct List {
    kind: String,
    version: u32,
    /// By the album's folder inside the music folder.
    albums: BTreeMap<String, Vec<Put>>,
}

/// An album on the computer, ready to go.
#[derive(Clone, Debug)]
pub struct Album {
    /// Its folder on the phone.
    pub rel: String,
    pub files: Vec<(PathBuf, Put)>,
}

#[derive(Serialize, Debug, PartialEq)]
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
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Wanted {
    pub dir: String,
    /// Its folder on the phone.
    pub rel: String,
    /// Still to copy.
    pub bytes: u64,
    /// "add", or why not: "there", "yours" (copied by hand) or "gone" (not in
    /// the library, or its files aren't there now).
    pub what: &'static str,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    pub added: usize,
    pub removed: usize,
    /// Files left alone: they are no longer the ones nplay put there.
    pub kept: usize,
    pub stopped: bool,
}

/// The phone's storage, as the desktop shows it.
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
    let music = stores.iter().map(|s| s.join("Music")).find(|m| m.is_dir());
    match music {
        Some(m) => Cable::Open(m),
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

/// A path from the list, which is a file on a phone: only ever inside `music`.
fn at(music: &Path, rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    let plain = !rel.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)));
    plain.then(|| music.join(p))
}

pub fn with_end(p: &Path, end: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(end);
    s.into()
}

pub fn size(p: &Path) -> Option<u64> {
    fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len())
}

fn read_list(music: &Path) -> Result<List, String> {
    let main = music.join(LIST);
    let new = with_end(&main, ".new");
    // Cut off between the two steps of a save: the new one is whole.
    let from = if main.exists() { main } else { new };
    let text = match fs::read_to_string(&from) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(List::default()),
        Err(e) => return Err(format!("couldn't read nplay's list on the phone: {e}")),
    };
    match serde_json::from_str::<List>(&text) {
        Ok(l) if l.kind == KIND && l.version <= FORMAT => Ok(l),
        Ok(l) if l.kind == KIND => Err("a newer nplay manages this phone".into()),
        _ => Err(format!("nplay's list on the phone ({LIST}) can't be read, so nothing was changed")),
    }
}

fn write_list(music: &Path, list: &mut List) -> Result<(), String> {
    list.kind = KIND.into();
    list.version = FORMAT;
    let text = serde_json::to_string(list).map_err(|e| e.to_string())?;
    let main = music.join(LIST);
    let new = with_end(&main, ".new");
    let save = || {
        // Nothing of nplay's left: no list either.
        if list.albums.is_empty() {
            return [&new, &main].into_iter().filter(|p| p.exists()).try_for_each(fs::remove_file);
        }
        let mut f = fs::File::create(&new)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&new, &main)
    };
    save().map_err(|e| format!("couldn't write nplay's list on the phone: {e}"))
}

/// Every file in the music folder, by its path inside it.
fn files(music: &Path) -> BTreeMap<String, u64> {
    walkdir::WalkDir::new(music)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let rel = e.path().strip_prefix(music).ok()?.to_string_lossy().into_owned();
            Some((rel, e.metadata().ok()?.len()))
        })
        .collect()
}

pub fn on_phone(music: &Path) -> Result<Vec<OnPhone>, String> {
    let list = read_list(music)?;
    let there = files(music);
    let sizes: BTreeMap<String, u64> = there.iter().map(|(p, s)| (key(p), *s)).collect();
    let mut out = Vec::new();
    let mut ours: BTreeSet<String> = BTreeSet::new();
    for (rel, puts) in &list.albums {
        let mut a = OnPhone { rel: rel.clone(), tracks: 0, bytes: 0, ours: true, missing: 0 };
        for p in puts {
            let k = key(&p.path);
            match sizes.get(&k) {
                Some(s) => {
                    a.bytes += s;
                    a.tracks += usize::from(crate::is_audio(Path::new(&p.path)));
                }
                None => a.missing += 1,
            }
            ours.insert(k);
        }
        // All gone: removed on the phone itself.
        if a.missing < puts.len() {
            out.push(a);
        }
    }
    let mut hand: BTreeMap<String, OnPhone> = BTreeMap::new();
    for (path, bytes) in there.iter().filter(|(p, _)| !ours.contains(&key(p)) && crate::is_audio(Path::new(p))) {
        let rel = Path::new(path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let a = hand.entry(rel.clone()).or_insert(OnPhone { rel, tracks: 0, bytes: 0, ours: false, missing: 0 });
        a.tracks += 1;
        a.bytes += bytes;
    }
    out.extend(hand.into_values());
    out.sort_by_key(|a| key(&a.rel));
    Ok(out)
}

/// What each album that is wanted would do. `None` for one not in the library.
pub fn wanted(music: &Path, albums: &[(String, Option<Album>)]) -> Result<Vec<Wanted>, String> {
    let list = read_list(music)?;
    let ours: BTreeMap<String, &Vec<Put>> = list.albums.iter().map(|(r, p)| (key(r), p)).collect();
    let there: BTreeMap<String, u64> = files(music).into_iter().map(|(p, s)| (key(&p), s)).collect();
    Ok(albums
        .iter()
        .map(|(dir, a)| {
            let Some(a) = a else { return Wanted { dir: dir.clone(), rel: String::new(), bytes: 0, what: "gone" } };
            let bytes: u64 = a
                .files
                .iter()
                .filter(|(_, p)| there.get(&key(&p.path)) != Some(&p.size))
                .map(|(_, p)| p.size)
                .sum();
            let what = if !ours.contains_key(&key(&a.rel)) && a.files.iter().any(|(_, p)| there.contains_key(&key(&p.path))) {
                "yours"
            } else if bytes == 0 {
                "there"
            } else {
                "add"
            };
            Wanted { dir: dir.clone(), rel: a.rel.clone(), bytes, what }
        })
        .collect())
}

/// Remove `dir` and the folders above it while they are empty, never `music`.
fn tidy(music: &Path, dir: Option<&Path>) {
    let mut dir = dir;
    while let Some(d) = dir.filter(|d| *d != music && d.starts_with(music)) {
        let empty = fs::read_dir(d).is_ok_and(|mut r| r.next().is_none());
        if !empty || fs::remove_dir(d).is_err() {
            return;
        }
        dir = d.parent();
    }
}

fn remove_album(music: &Path, puts: &[Put]) -> Result<usize, String> {
    let mut kept = 0;
    let mut dirs = BTreeSet::new();
    for p in puts {
        let Some(path) = at(music, &p.path) else { continue };
        let part = with_end(&path, PART);
        if part.exists() {
            fs::remove_file(&part).map_err(|e| format!("couldn't remove {}: {e}", p.path))?;
        }
        match size(&path) {
            Some(s) if s == p.size => {
                fs::remove_file(&path).map_err(|e| format!("couldn't remove {}: {e}", p.path))?
            }
            Some(_) => kept += 1,
            None => {}
        }
        dirs.extend(path.parent().map(Path::to_path_buf));
    }
    // The deepest first.
    for d in dirs.iter().rev() {
        tidy(music, Some(d));
    }
    Ok(kept)
}

pub fn copy(from: &Path, to: &Path, want: u64, step: &mut dyn FnMut(u64) -> bool) -> Result<(), String> {
    let part = with_end(to, PART);
    let fail = |e: std::io::Error| format!("couldn't copy {}: {e}", to.file_name().unwrap_or_default().to_string_lossy());
    let run = |step: &mut dyn FnMut(u64) -> bool| -> Result<(), String> {
        let mut src = fs::File::open(from).map_err(fail)?;
        let mut dst = fs::File::create(&part).map_err(fail)?;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = src.read(&mut buf).map_err(fail)?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n]).map_err(fail)?;
            if !step(n as u64) {
                return Err(STOPPED.into());
            }
        }
        dst.sync_all().map_err(fail)?;
        drop(dst);
        if size(&part) != Some(want) {
            return Err(format!("{} didn't arrive whole", to.file_name().unwrap_or_default().to_string_lossy()));
        }
        fs::rename(&part, to).map_err(fail)
    };
    run(step).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })
}

/// Remove, then add. `step` is told of every stretch copied, with the album's
/// place in `add`, and says whether to go on.
pub fn sync(
    music: &Path,
    free: Option<u64>,
    add: &[Album],
    remove: &[String],
    step: &mut dyn FnMut(usize, u64) -> bool,
) -> Result<Done, String> {
    // One that is to go isn't added again.
    if add.iter().any(|a| remove.iter().any(|r| key(r) == key(&a.rel))) {
        return Err("The same album is to be added and removed.".into());
    }
    let mut list = read_list(music)?;
    let mut done = Done::default();

    // Said before anything is touched.
    let there: BTreeMap<String, u64> = files(music).into_iter().map(|(p, s)| (key(&p), s)).collect();
    let sum = |puts: &mut dyn Iterator<Item = &Put>, missing: bool| -> u64 {
        puts.filter(|p| (there.get(&key(&p.path)) == Some(&p.size)) != missing).map(|p| p.size).sum()
    };
    let need = sum(&mut add.iter().flat_map(|a| a.files.iter().map(|(_, p)| p)), true);
    let freed = sum(&mut remove.iter().filter_map(|r| list.albums.get(r)).flatten(), false);
    if need > 0 && free.is_some_and(|f| need + SPARE > f + freed) {
        return Err("There isn't enough room on the phone for that. Nothing was changed.".into());
    }

    for rel in remove {
        let Some(puts) = list.albums.get(rel) else { continue };
        done.kept += remove_album(music, puts)?;
        list.albums.remove(rel);
        write_list(music, &mut list)?;
        done.removed += 1;
    }

    for (i, a) in add.iter().enumerate() {
        if !step(i, 0) {
            done.stopped = true;
            return Ok(done);
        }
        let known = list.albums.keys().find(|r| key(r) == key(&a.rel)).cloned();
        if known.is_none() && a.files.iter().any(|(_, p)| there.contains_key(&key(&p.path))) {
            // Copied there by hand: not nplay's to touch.
            continue;
        }
        // What it held before may have other files: they stay listed.
        let mut puts: Vec<Put> = a.files.iter().map(|(_, p)| p.clone()).collect();
        if let Some(old) = known.and_then(|r| list.albums.remove(&r)) {
            let now: BTreeSet<String> = puts.iter().map(|p| key(&p.path)).collect();
            puts.extend(old.into_iter().filter(|p| !now.contains(&key(&p.path)) && there.contains_key(&key(&p.path))));
        }
        list.albums.insert(a.rel.clone(), puts);
        write_list(music, &mut list)?;
        for (from, p) in &a.files {
            let to = at(music, &p.path).ok_or_else(|| format!("not a place on the phone: {}", p.path))?;
            if size(&to) == Some(p.size) {
                continue;
            }
            if let Some(d) = to.parent() {
                fs::create_dir_all(d).map_err(|e| format!("couldn't make a folder on the phone: {e}"))?;
            }
            match copy(from, &to, p.size, &mut |n| step(i, n)) {
                Ok(()) => {}
                Err(e) if e == STOPPED => {
                    done.stopped = true;
                    return Ok(done);
                }
                Err(e) => return Err(e),
            }
        }
        done.added += 1;
    }
    Ok(done)
}

#[cfg(test)]
#[path = "phone_tests.rs"]
mod tests;
