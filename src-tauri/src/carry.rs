//! The discography in one file, for a device that has neither ndisc nor the
//! music folders, such as a phone (nref docs/device-sync-plan.md, step 6).
//!
//! ndisc's two files travel as it wrote them, with a small copy of each cover.
//! ndisc stays the only writer: a device takes a whole newer copy or none.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine};
use rayon::prelude::*;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

use crate::{listening::write_whole, locate, CatalogueManifest, CatalogueRelease, LibrarySource};

const KIND: &str = "nplay-discography";
const VERSION: u32 = 1;
/// The longer side of a small cover: sharp at three across on a phone.
const COVER_PX: u32 = 320;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Carried<'a> {
    kind: String,
    version: u32,
    #[serde(borrow)]
    catalogue: Cow<'a, str>,
    #[serde(borrow)]
    cover_marks: Cow<'a, str>,
    /// By the release's number in this discography; JPEG, in base64.
    #[serde(borrow)]
    covers: BTreeMap<i64, Cow<'a, str>>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub releases: usize,
    pub covers: usize,
}

/// Whose discography a catalogue is, and when it was written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Stamp {
    generated_at: i64,
    discography: Whose,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Whose {
    id: String,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Each release's cover on this device, for the ones that have one.
fn covers_here(
    conn: &Connection,
    manifest: &CatalogueManifest,
    sources: &[LibrarySource],
) -> Result<Vec<(i64, PathBuf)>, String> {
    let by_dir = |table: &str| -> Result<HashMap<String, String>, String> {
        conn.prepare(&format!("SELECT dir, cover_path FROM {table} WHERE cover_path IS NOT NULL AND dir <> ''"))
            .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .map_err(text)
    };
    let (here, away) = (by_dir("albums")?, by_dir("elsewhere")?);
    let releases: Vec<&CatalogueRelease> = manifest.releases.iter().collect();
    let dirs = locate(conn, &releases, &manifest.roots, sources)?;
    Ok(releases
        .iter()
        .zip(dirs)
        .filter_map(|(r, dir)| {
            let cover = match dir {
                Some(d) => here.get(&d),
                None => away.get(&r.dir),
            };
            Some((r.id?, PathBuf::from(cover?)))
        })
        .collect())
}

/// A small JPEG of an image, by ffmpeg. None if it can't be read.
pub fn small_jpeg(image: &Path) -> Option<Vec<u8>> {
    let fit = format!("scale='min({COVER_PX},iw)':'min({COVER_PX},ih)':force_original_aspect_ratio=decrease");
    let out = crate::tools::command("ffmpeg")
        .ok()?
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(image)
        .args(["-map", "0:v:0", "-frames:v", "1", "-vf", &fit, "-q:v", "5", "-f", "mjpeg", "-"])
        .output()
        .ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

/// Write the file to `dest`, from the folder ndisc shares its own in.
pub fn save(
    conn: &Connection,
    shared: &Path,
    sources: &[LibrarySource],
    dest: &Path,
    small: impl Fn(&Path) -> Option<Vec<u8>> + Sync,
) -> Result<Counts, String> {
    let read = |name: &str| {
        fs::read_to_string(shared.join(name)).map_err(|_| "ndisc hasn't written a discography here yet".to_string())
    };
    let (catalogue, cover_marks) = (read("catalogue.json")?, read("cover-marks.json")?);
    let manifest: CatalogueManifest = serde_json::from_str(&catalogue).map_err(text)?;
    let images = covers_here(conn, &manifest, sources)?;
    // ffmpeg for each: some of the processor, not all of it.
    let pool = rayon::ThreadPoolBuilder::new().num_threads(6).build().map_err(text)?;
    let covers: BTreeMap<i64, Cow<str>> = pool.install(|| {
        images
            .par_iter()
            .filter_map(|(id, path)| Some((*id, Cow::Owned(STANDARD.encode(small(path)?)))))
            .collect()
    });
    let done = Counts { releases: manifest.releases.len() + manifest.without_folder.len(), covers: covers.len() };
    let file = Carried {
        kind: KIND.into(),
        version: VERSION,
        catalogue: catalogue.into(),
        cover_marks: cover_marks.into(),
        covers,
    };
    write_whole(dest, &serde_json::to_string(&file).map_err(text)?)?;
    Ok(done)
}

/// Take such a file as this device's discography. Refused if it is someone
/// else's, or older than the one here. `small` is where the covers go.
pub fn load(raw: &str, shared: &Path, small: &Path) -> Result<Counts, String> {
    let not_ours = "that isn't a discography saved by nplay";
    let file: Carried = serde_json::from_str(raw).map_err(|_| not_ours)?;
    if file.kind != KIND {
        return Err(not_ours.into());
    }
    if file.version > VERSION {
        return Err("that file is from a newer nplay".into());
    }
    let manifest: CatalogueManifest = serde_json::from_str(&file.catalogue).map_err(|_| not_ours)?;
    serde_json::from_str::<crate::CoverMarksFile>(&file.cover_marks).map_err(|_| not_ours)?;
    let new: Stamp = serde_json::from_str(&file.catalogue).map_err(|_| not_ours)?;
    if new.discography.id.is_empty() {
        return Err("that file doesn't say whose discography it is: save it again with a newer ndisc".into());
    }
    if let Some(old) = fs::read_to_string(shared.join("catalogue.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Stamp>(&raw).ok())
    {
        if old.discography.id != new.discography.id {
            return Err("that is another person's discography".into());
        }
        if old.generated_at > new.generated_at {
            return Err("the discography here is newer than that file".into());
        }
    }

    let fresh = small.with_extension("new");
    let _ = fs::remove_dir_all(&fresh);
    fs::create_dir_all(&fresh).map_err(text)?;
    for (id, jpeg) in &file.covers {
        let bytes = STANDARD.decode(jpeg.as_bytes()).map_err(|_| not_ours)?;
        fs::write(fresh.join(format!("{id}.jpg")), bytes).map_err(text)?;
    }
    if small.exists() {
        fs::remove_dir_all(small).map_err(text)?;
    }
    fs::rename(&fresh, small).map_err(text)?;
    // The catalogue last: it says which copy this is.
    write_whole(&shared.join("cover-marks.json"), &file.cover_marks)?;
    write_whole(&shared.join("catalogue.json"), &file.catalogue)?;
    Ok(Counts { releases: manifest.releases.len() + manifest.without_folder.len(), covers: file.covers.len() })
}

/// Give a small cover to every release that has no other here. Runs after the
/// catalogue join. Without the folder, which only `load` makes, it does nothing.
pub fn use_small_covers(conn: &Connection, raw: &str, small: &Path, sources: &[LibrarySource]) -> Result<(), String> {
    if !small.is_dir() {
        return Ok(());
    }
    let manifest: CatalogueManifest = serde_json::from_str(raw).map_err(text)?;
    let releases: Vec<&CatalogueRelease> = manifest.releases.iter().collect();
    let dirs = locate(conn, &releases, &manifest.roots, sources)?;
    let tx = conn.unchecked_transaction().map_err(text)?;
    for (r, dir) in releases.iter().zip(dirs) {
        let Some(cover) = r.id.map(|id| small.join(format!("{id}.jpg"))).filter(|p| p.is_file()) else { continue };
        let (table, dir) = match &dir {
            Some(d) => ("albums", d.as_str()),
            None => ("elsewhere", r.dir.as_str()),
        };
        tx.execute(
            &format!("UPDATE {table} SET cover_path = ?1 WHERE dir = ?2 AND cover_path IS NULL"),
            params![cover.to_string_lossy(), dir],
        )
        .map_err(text)?;
    }
    tx.commit().map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apply_catalogue_json, apply_cover_marks_json, place};

    fn library(path: &str, albums: &[(&str, Option<&str>)]) -> (Connection, Vec<LibrarySource>) {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::SCHEMA).unwrap();
        c.execute_batch(place::SCHEMA).unwrap();
        for col in ["label", "catalog", "collections", "mark"] {
            c.execute(&format!("ALTER TABLE albums ADD COLUMN {col} TEXT"), []).unwrap();
        }
        for (dir, cover) in albums {
            c.execute("INSERT INTO albums (artist, album, dir, cover_path) VALUES ('', '', ?1, ?2)", params![dir, cover])
                .unwrap();
        }
        let source =
            LibrarySource { name: "music".into(), path: path.into(), primary: true, exists: true, covers: None };
        (c, vec![source])
    }

    fn catalogue(whose: &str, at: i64) -> String {
        format!(
            r#"{{"version":2,"generatedAt":{at},"discography":{{"id":"{whose}"}},"roots":{{"music":"/computer"}},
            "collections":[{{"id":1,"name":"Bandcamp"}}],
            "releases":[
              {{"id":7,"artist":"A","title":"One","dir":"/computer/A/One","root":"music","relpath":"A/One"}},
              {{"id":8,"artist":"B","title":"Two","dir":"/computer/B/Two","root":"music","relpath":"B/Two","label":"L"}},
              {{"id":9,"artist":"C","title":"Three","dir":"/computer/C/Three","root":"music","relpath":"C/Three"}}],
            "withoutFolder":[{{"id":10,"artist":"D","title":"Four","dir":""}}]}}"#
        )
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nplay-carry-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_phone_gets_every_release_with_its_cover() {
        let t = folder("whole");
        let (pc, phone) = (t.join("pc"), t.join("phone"));
        fs::create_dir_all(&pc).unwrap();
        fs::write(pc.join("catalogue.json"), catalogue("me", 5)).unwrap();
        fs::write(pc.join("cover-marks.json"), r#"{"releases":[{"dir":"/computer/B/Two","physical":true}]}"#).unwrap();
        // "Three" has no cover on the computer either.
        let (c, s) = library(
            "/computer",
            &[("/computer/A/One", Some("/one.png")), ("/computer/B/Two", Some("/two.png")), ("/computer/C/Three", None)],
        );
        let file = t.join("out.json");
        let small = |p: &Path| Some(p.to_string_lossy().into_owned().into_bytes());
        assert_eq!(save(&c, &pc, &s, &file, small).unwrap(), Counts { releases: 4, covers: 2 });

        let covers = t.join("small");
        let raw = fs::read_to_string(&file).unwrap();
        assert_eq!(load(&raw, &phone, &covers).unwrap(), Counts { releases: 4, covers: 2 });
        for name in ["catalogue.json", "cover-marks.json"] {
            assert_eq!(fs::read(pc.join(name)).unwrap(), fs::read(phone.join(name)).unwrap(), "{name} unchanged");
        }

        // The phone has the first album, without a cover of its own.
        let (c, s) = library("/phone", &[("/phone/A/One", None)]);
        let cat = fs::read_to_string(phone.join("catalogue.json")).unwrap();
        apply_catalogue_json(&c, &cat, &s).unwrap();
        let marks = fs::read_to_string(phone.join("cover-marks.json")).unwrap();
        apply_cover_marks_json(&c, &marks, Some(&cat), &s).unwrap();
        use_small_covers(&c, &cat, &covers, &s).unwrap();
        let here: String = c.query_row("SELECT cover_path FROM albums", [], |r| r.get(0)).unwrap();
        assert_eq!(fs::read_to_string(here).unwrap(), "/one.png");
        let away = place::list_elsewhere(&c).unwrap();
        assert_eq!(away.iter().map(|a| a.album.as_str()).collect::<Vec<_>>(), ["Two", "Three", "Four"]);
        assert_eq!(fs::read_to_string(away[0].cover_path.as_ref().unwrap()).unwrap(), "/two.png");
        assert!(away[0].mark.is_some() && away[1].cover_path.is_none());
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn an_albums_own_cover_stays() {
        let t = folder("own");
        fs::write(t.join("7.jpg"), "small").unwrap();
        let (c, s) = library("/phone", &[("/phone/A/One", Some("/phone/A/One/cover.jpg"))]);
        apply_catalogue_json(&c, &catalogue("me", 5), &s).unwrap();
        use_small_covers(&c, &catalogue("me", 5), &t, &s).unwrap();
        let cover: String = c.query_row("SELECT cover_path FROM albums", [], |r| r.get(0)).unwrap();
        assert_eq!(cover, "/phone/A/One/cover.jpg");
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn takes_only_its_own_discography_and_never_an_older_one() {
        let t = folder("rules");
        let (shared, small) = (t.join("shared"), t.join("small"));
        let file = |whose: &str, at: i64, cover: &str| {
            serde_json::json!({"kind": KIND, "version": 1, "catalogue": catalogue(whose, at),
                "coverMarks": r#"{"releases":[]}"#, "covers": {"7": STANDARD.encode(cover)}})
            .to_string()
        };
        load(&file("me", 5, "five"), &shared, &small).unwrap();
        for (raw, why) in [
            (file("someone", 9, "x"), "another person's"),
            (file("me", 4, "x"), "is newer"),
            (file("", 9, "x"), "whose"),
            ("{}".to_string(), "isn't a discography"),
            (file("me", 9, "x").replace(KIND, "nplay-listening"), "isn't a discography"),
            (file("me", 9, "x").replace("\"version\":1}", "\"version\":2}"), "newer nplay"),
        ] {
            let e = load(&raw, &shared, &small).unwrap_err();
            assert!(e.contains(why), "{e}");
            assert_eq!(fs::read_to_string(small.join("7.jpg")).unwrap(), "five", "nothing changed: {why}");
            assert!(fs::read_to_string(shared.join("catalogue.json")).unwrap().contains("\"generatedAt\":5"));
        }
        load(&file("me", 6, "six"), &shared, &small).unwrap();
        assert_eq!(fs::read_to_string(small.join("7.jpg")).unwrap(), "six");
        let _ = fs::remove_dir_all(&t);
    }

    /// Make the file from a copy of a real library:
    /// NPLAY_CARRY_DB=copy.db NPLAY_CARRY_OUT=out.json cargo test real_ -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_library() {
        let var = |k: &str| std::env::var(k).unwrap();
        let c = Connection::open(var("NPLAY_CARRY_DB")).unwrap();
        let shared = crate::suite_shared_dir().unwrap();
        let sources = crate::library_sources_from(crate::DEFAULT_MUSIC_ROOT, &crate::load_suite_roots());
        apply_catalogue_json(&c, &fs::read_to_string(shared.join("catalogue.json")).unwrap(), &sources).unwrap();
        let began = std::time::Instant::now();
        println!("{:?} in {:?}", save(&c, &shared, &sources, Path::new(&var("NPLAY_CARRY_OUT")), small_jpeg), began.elapsed());
    }
}
