//! What Sync carries besides the music: my listening both ways, and the
//! discography to the phone (nref docs/device-sync-plan.md, step 8b).
//!
//! The two nplays never run on each other. Each leaves files for the other in
//! nplay's shared folder on the phone, which the computer reaches by cable. A
//! file is named after what is in it, so what hasn't changed isn't sent again.
//! The merging is listening.rs's, and questions are only asked on the computer.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::listening::{self, Chosen, Outcome, Places, Run};
use crate::merge::id_of;
use crate::phone::with_end;

/// Inside the phone's storage. Android lets nplay use it without asking.
pub const FOLDER: &str = "Android/media/uk.fizx.nplay";
const PHONE: &str = "from-phone-";
const COMPUTER: &str = "from-computer-";
pub const DISCOGRAPHY: &str = "discography-";
/// Left when music was added or removed: the phone scans, and deletes it.
const SCAN: &str = "scan.json";
const KIND: &str = "nplay-from-phone";
const FORMAT: u32 = 1;

/// What the phone says about itself.
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct FromPhone {
    kind: String,
    version: u32,
    /// The computer's last file it took in.
    took: String,
    /// Why the last one couldn't be.
    error: Option<String>,
    discography: Option<Stamp>,
    listening: String,
}

/// Which copy of whose discography a device has.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Stamp {
    pub id: String,
    pub generated_at: i64,
    /// Of both its files, which travel exactly as ndisc wrote them.
    pub hash: String,
}

pub fn stamp(shared: &Path) -> Option<Stamp> {
    let raw = fs::read_to_string(shared.join("catalogue.json")).ok()?;
    let marks = fs::read_to_string(shared.join("cover-marks.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    Some(Stamp {
        id: v["discography"]["id"].as_str().filter(|i| !i.is_empty())?.into(),
        generated_at: v["generatedAt"].as_i64().unwrap_or(0),
        hash: id_of(&[&raw, &marks]),
    })
}

/// The same for the same listening, whenever it was saved.
fn hash_of(listening: &str) -> Result<String, String> {
    let mut v: serde_json::Value = serde_json::from_str(listening).map_err(|e| e.to_string())?;
    if let Some(o) = v.as_object_mut() {
        o.remove("savedAt");
    }
    Ok(id_of(&[&v.to_string()]))
}

/// The file with this beginning, and what its name says.
fn there(dir: &Path, prefix: &str) -> Option<(String, PathBuf)> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let hash = name.strip_prefix(prefix)?.strip_suffix(".json")?.to_string();
            let at = e.metadata().and_then(|m| m.modified()).ok();
            Some((at, hash, e.path()))
        })
        .max_by_key(|(at, ..)| *at)
        .map(|(_, hash, path)| (hash, path))
}

/// Take away the files with this beginning, but for one.
pub fn clear(dir: &Path, prefix: &str, but: Option<&str>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(prefix) && but != Some(name.as_str()) {
            let _ = fs::remove_file(e.path());
        }
    }
}

fn put(dir: &Path, prefix: &str, hash: &str, text: &str) -> Result<(), String> {
    let name = format!("{prefix}{hash}.json");
    let to = dir.join(&name);
    let part = with_end(&to, ".part");
    let write = || {
        fs::write(&part, text)?;
        fs::rename(&part, &to)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("couldn't write to nplay's folder on the phone: {e}")
    })?;
    clear(dir, prefix, Some(&name));
    Ok(())
}

fn said(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional().map_err(|e| e.to_string())
}

fn say(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)", params![key, value])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

const TOOK: &str = "share.took";
const ERROR: &str = "share.error";

// --- On the phone ------------------------------------------------------------

/// Leave this phone's listening for the computer, if it isn't there already.
pub fn leave(conn: &Connection, dir: &Path, shared: &Path, playlists: &[Chosen]) -> Result<(), String> {
    let stamp = stamp(shared);
    let (listening, _) = listening::save(conn, playlists, stamp.as_ref().map(|s| s.id.clone()))?;
    let me = FromPhone {
        kind: KIND.into(),
        version: FORMAT,
        took: said(conn, TOOK)?.unwrap_or_default(),
        error: said(conn, ERROR)?.filter(|e| !e.is_empty()),
        discography: stamp,
        listening,
    };
    let of = me.discography.as_ref().map(|s| s.hash.as_str()).unwrap_or("");
    let hash = id_of(&[&hash_of(&me.listening)?, &me.took, me.error.as_deref().unwrap_or(""), of]);
    if there(dir, PHONE).is_some_and(|(h, _)| h == hash) {
        return Ok(());
    }
    put(dir, PHONE, &hash, &serde_json::to_string(&me).map_err(|e| e.to_string())?)
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    pub listening: Option<Outcome>,
    pub discography: bool,
    /// There is other music than before.
    pub scan: bool,
    pub error: Option<String>,
}

/// Take in what the computer left. `None` when there is nothing.
pub fn take(
    conn: &Connection,
    dir: &Path,
    shared: &Path,
    small: &Path,
    places: &Places,
    playlists: &[Chosen],
) -> Result<Option<Taken>, String> {
    let mut out = Taken::default();
    let mut any = false;
    let mut wrong = Vec::new();
    if let Some((_, path)) = there(dir, DISCOGRAPHY) {
        any = true;
        match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|raw| crate::carry::load(&raw, shared, small)) {
            Ok(_) => out.discography = true,
            Err(e) => wrong.push(format!("Discography: {e}")),
        }
        clear(dir, DISCOGRAPHY, None);
    }
    if let Some((hash, path)) = there(dir, COMPUTER) {
        any = true;
        let id = stamp(shared).map(|s| s.id);
        let load = || {
            let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let file = listening::read(&raw, id.as_deref())?;
            listening::load(conn, &file, playlists, &HashMap::new(), places, Run::Apply)
        };
        match load() {
            Ok(o) => {
                out.listening = Some(o);
                say(conn, TOOK, &hash)?;
            }
            Err(e) => wrong.push(format!("My listening: {e}")),
        }
        clear(dir, COMPUTER, None);
    }
    if dir.join(SCAN).exists() {
        any = true;
        out.scan = true;
        let _ = fs::remove_file(dir.join(SCAN));
    }
    if !any {
        return Ok(None);
    }
    out.error = (!wrong.is_empty()).then(|| wrong.join("\n"));
    say(conn, ERROR, out.error.as_deref().unwrap_or(""))?;
    Ok(Some(out))
}

// --- On the computer ---------------------------------------------------------

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    /// nplay there has left its file. It does when it is first opened.
    pub ready: bool,
    /// A copy of the phone's listening on this computer, to load.
    pub path: Option<String>,
    /// What loading it would do.
    pub listening: Option<Outcome>,
    /// The phone hasn't got this computer's listening as it is now.
    pub send: bool,
    /// "none" (ndisc has written none here), "same", "waiting" (sent, and not
    /// yet taken in), "send", "newer" (the phone's is) or "other" (somebody
    /// else's).
    pub discography: &'static str,
    /// Why nothing can be exchanged, or what went wrong on the phone last time.
    pub error: Option<String>,
}

fn from_phone(dir: &Path) -> Result<Option<FromPhone>, String> {
    let Some((_, path)) = there(dir, PHONE) else { return Ok(None) };
    let bad = |e: String| format!("couldn't read what the phone left: {e}");
    let raw = fs::read_to_string(path).map_err(|e| bad(e.to_string()))?;
    let me: FromPhone = serde_json::from_str(&raw).map_err(|e| bad(e.to_string()))?;
    if me.kind != KIND || me.version > FORMAT {
        return Err("nplay on the phone is newer than this one. Update nplay here first.".into());
    }
    Ok(Some(me))
}

fn about(mine: Option<&Stamp>, theirs: Option<&Stamp>, waiting: Option<String>) -> &'static str {
    match (mine, theirs) {
        (None, _) => "none",
        (Some(m), Some(t)) if m.id != t.id => "other",
        (Some(m), Some(t)) if m.hash == t.hash => "same",
        (Some(m), Some(t)) if t.generated_at > m.generated_at => "newer",
        (Some(m), _) if waiting.as_ref() == Some(&m.hash) => "waiting",
        _ => "send",
    }
}

/// `keep` is where the copy of the phone's listening goes.
pub fn look(
    conn: &Connection,
    dir: &Path,
    shared: &Path,
    keep: &Path,
    places: &Places,
    playlists: &[Chosen],
) -> Result<Look, String> {
    let mut out = Look { ready: false, path: None, listening: None, send: false, discography: "none", error: None };
    let Some(me) = from_phone(dir)? else { return Ok(out) };
    out.ready = true;
    out.error = me.error.clone();
    let mine = stamp(shared);
    out.discography = about(mine.as_ref(), me.discography.as_ref(), there(dir, DISCOGRAPHY).map(|(h, _)| h));
    let file = match listening::read(&me.listening, mine.as_ref().map(|s| s.id.as_str())) {
        Ok(f) => f,
        Err(e) => {
            out.error = Some(e);
            return Ok(out);
        }
    };
    listening::write_whole(keep, &me.listening)?;
    out.path = Some(keep.to_string_lossy().into_owned());
    out.listening = Some(listening::load(conn, &file, playlists, &HashMap::new(), places, Run::Preview)?);
    let (json, _) = listening::save(conn, playlists, mine.map(|s| s.id))?;
    out.send = !has(dir, &me, &hash_of(&json)?);
    Ok(out)
}

fn has(dir: &Path, me: &FromPhone, hash: &str) -> bool {
    match there(dir, COMPUTER) {
        Some((waiting, _)) => waiting == hash,
        None => me.took == hash,
    }
}

/// Leave this computer's listening for the phone. False if it has it already.
pub fn send(conn: &Connection, dir: &Path, shared: &Path, playlists: &[Chosen]) -> Result<bool, String> {
    let me = from_phone(dir)?.ok_or("nplay on the phone hasn't been opened yet")?;
    let (json, _) = listening::save(conn, playlists, stamp(shared).map(|s| s.id))?;
    let hash = hash_of(&json)?;
    if has(dir, &me, &hash) {
        return Ok(false);
    }
    put(dir, COMPUTER, &hash, &json)?;
    Ok(true)
}

/// Have the phone scan its music when nplay is next open there.
pub fn ask_for_scan(dir: &Path) -> Result<(), String> {
    fs::write(dir.join(SCAN), "{}").map_err(|e| format!("couldn't write to nplay's folder on the phone: {e}"))
}

#[cfg(test)]
#[path = "share_tests.rs"]
mod tests;
