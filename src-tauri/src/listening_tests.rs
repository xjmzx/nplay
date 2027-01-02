use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

/// A device with its own folders and library.
struct Device {
    /// Removed at the end, with all in it.
    top: PathBuf,
    root: PathBuf,
    db: Connection,
    chosen: Vec<Chosen>,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

/// (artist, album, title, length)
type Mix<'a> = (&'a str, &'a str, &'a str, f64);
const ONE: Mix = ("Rob", "Series", "Visit", 3600.0);
const TWO: Mix = ("Various Artists", "X", "X-02", 4000.0);

impl Device {
    fn new(folder: &str, mixes: &[Mix]) -> Self {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("nplay-listening-{}-{n}", std::process::id()));
        let db = Connection::open_in_memory().unwrap();
        for s in [crate::SCHEMA, stars::SCHEMA, SCHEMA] {
            db.execute_batch(s).unwrap();
        }
        let d = Device { root: root.join(folder), top: root, db, chosen: Vec::new() };
        mixes.iter().for_each(|m| d.add(*m));
        d
    }
    fn add(&self, (artist, album, title, len): Mix) {
        let dir = self.root.join(artist).join(album);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{title}.mp3"));
        fs::write(&path, "audio").unwrap();
        self.db.execute("INSERT OR IGNORE INTO albums (artist, album, dir) VALUES (?1, ?2, ?3)", params![artist, album, dir.to_str()]).unwrap();
        self.db
            .execute(
                "INSERT INTO tracks (album_id, title, path, duration) VALUES ((SELECT id FROM albums WHERE dir = ?1), ?2, ?3, ?4)",
                params![dir.to_str(), title, path.to_str(), len],
            )
            .unwrap();
    }
    fn side(&self, m: Mix) -> PathBuf {
        self.root.join(m.0).join(m.1).join(format!("{}.ndj", m.2))
    }
    fn mark(&self, m: Mix, text: &str) {
        fs::write(self.side(m), text).unwrap();
    }
    fn text(&self, m: Mix) -> Option<String> {
        fs::read_to_string(self.side(m)).ok()
    }
    fn save(&self) -> String {
        save(&self.db, &self.chosen, Some("me".into())).unwrap().0
    }
    fn places(&self) -> Places {
        Places { replaced: self.root.join("replaced"), playlists: self.root.join("lists") }
    }
    fn run(&self, raw: &str, choices: &[(&str, &str)], run: Run) -> Outcome {
        let choices = choices.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        load(&self.db, &read(raw, Some("me")).unwrap(), &self.chosen, &choices, &self.places(), run).unwrap()
    }
    fn load(&self, raw: &str) -> Vec<What> {
        // A preview says what happens, and leaves everything as it was.
        let before = self.all();
        let seen: Vec<What> = self.run(raw, &[], Run::Preview).tracklists.iter().map(|i| i.what).collect();
        assert_eq!(self.all(), before);
        let did: Vec<What> = self.run(raw, &[], Run::Apply).tracklists.iter().map(|i| i.what).collect();
        assert_eq!(seen, did);
        did
    }
    /// Every file and row there is.
    fn all(&self) -> Vec<String> {
        let mut out: Vec<String> = walkdir::WalkDir::new(&self.root)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .map(|e| format!("{}: {}", e.path().display(), fs::read_to_string(e.path()).unwrap()))
            .collect();
        out.sort();
        for t in ["stars", "listening_versions", "listening_heads", "listening_held"] {
            out.push(format!("{t} {}", self.db.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap()));
        }
        out
    }
    fn choose(&mut self, name: &str, list: &[(&str, &str, &str)]) {
        let entries = list.iter().map(|(a, b, t)| Entry { title: t.to_string(), artist: Some(a.to_string()), album: Some(b.to_string()), ..Default::default() }).collect::<Vec<_>>();
        let path = self.root.join("lists").join(format!("{name}.xspf"));
        let text = xspf(&self.db, name, &entries).unwrap();
        write_whole(&path, &text).unwrap();
        self.chosen.retain(|c| c.path != path.to_string_lossy());
        self.chosen.push(Chosen { path: path.to_string_lossy().into_owned(), text, entries });
    }
    /// The titles in a playlist file.
    fn titles(&self, name: &str) -> Vec<String> {
        let raw = fs::read_to_string(self.root.join("lists").join(format!("{name}.xspf"))).unwrap();
        raw.lines().filter_map(|l| l.strip_prefix("      <title>")?.strip_suffix("</title>").map(String::from)).collect()
    }
    fn reread(&mut self, paths: &[String]) {
        for p in paths.iter().cloned().chain(self.chosen.clone().into_iter().map(|c| c.path)).collect::<std::collections::BTreeSet<_>>() {
            let text = fs::read_to_string(&p).unwrap();
            let pick = |t: &str, tag: &str| t.split_once(&format!("<{tag}>")).and_then(|(_, r)| r.split_once("</")).map(|(v, _)| v.to_string());
            let entries = text
                .split("<track>")
                .skip(1)
                .map(|t| Entry { title: pick(t, "title").unwrap(), artist: pick(t, "creator"), album: pick(t, "album"), ..Default::default() })
                .collect();
            self.chosen.retain(|c| c.path != p);
            self.chosen.push(Chosen { path: p, text, entries });
        }
    }
}

const A: &str = "[ar:Rob]\n\na - one\nb - two\nc - three\n";
const A1: &str = "[ar:Rob]\n\n[00:01.00]a - one\nb - two\nc - three\n";
const A3: &str = "[ar:Rob]\n\na - one\nb - two\n[50:00.00]c - three\n";

#[test]
fn tracklists_reach_a_device_with_other_folders() {
    let pc = Device::new("data/music", &[ONE, TWO]);
    let mac = Device::new("Volumes/Disk", &[ONE]);
    pc.mark(ONE, A1);
    pc.mark(TWO, "x - y\n");
    let raw = pc.save();
    assert!(!raw.contains("data/music") && !raw.contains(".mp3"), "no path travels");
    assert_eq!(mac.load(&raw), [What::New, What::Waiting]);
    assert_eq!(mac.text(ONE).as_deref(), Some(A1));
    assert_eq!(mac.load(&raw), [What::Same, What::Waiting]);

    // What waits is passed on, and placed when its mix turns up.
    let phone = Device::new("phone", &[TWO]);
    assert_eq!(phone.load(&mac.save()), [What::Waiting, What::New]);
    mac.add(TWO);
    mac.run(r#"{"kind":"nplay-listening","version":1}"#, &[], Run::Arrived);
    assert_eq!(mac.text(TWO).as_deref(), Some("x - y\n"));
    assert!(held(&mac.db).unwrap().is_empty());
}

#[test]
fn marks_from_both_sides_are_joined_and_the_replaced_one_is_kept() {
    let (pc, phone) = (Device::new("pc", &[ONE]), Device::new("phone", &[ONE]));
    pc.mark(ONE, A);
    phone.load(&pc.save());
    let old = pc.save();
    phone.mark(ONE, A3);
    pc.mark(ONE, A1);
    assert_eq!(pc.load(&phone.save()), [What::Merged]);
    assert_eq!(pc.text(ONE).unwrap(), "[ar:Rob]\n\n[00:01.00]a - one\nb - two\n[50:00.00]c - three\n");
    let kept: Vec<_> = fs::read_dir(pc.places().replaced).unwrap().flatten().map(|e| fs::read_to_string(e.path()).unwrap()).collect();
    assert_eq!(kept, [A1]);
    assert_eq!(pc.load(&old), [What::Older]);
    assert_eq!(phone.load(&pc.save()), [What::Updated]);
    assert_eq!((phone.load(&pc.save()), pc.load(&phone.save())), (vec![What::Same], vec![What::Same]));
}

#[test]
fn a_question_changes_nothing_until_it_is_answered() {
    for (answer, left) in [("mine", A1), ("theirs", A3)] {
        let (pc, phone) = (Device::new("pc", &[ONE]), Device::new("phone", &[ONE]));
        pc.mark(ONE, A1);
        phone.mark(ONE, A3);
        let raw = phone.save();
        assert_eq!(pc.load(&raw), [What::Ask]);
        assert_eq!(pc.text(ONE).as_deref(), Some(A1));
        let asked = &pc.run(&raw, &[], Run::Preview).tracklists[0];
        assert_eq!((asked.why, asked.mine, asked.theirs), (Some(Why::NoBase), Some((1, 3)), Some((1, 3))));
        pc.run(&raw, &[(&asked.key, answer)], Run::Apply);
        assert_eq!(pc.text(ONE).as_deref(), Some(left));
        assert!(matches!(pc.load(&raw)[..], [What::Older | What::Same]), "asked once");
        phone.load(&pc.save());
        assert_eq!(phone.text(ONE).as_deref(), Some(left));
    }
}

#[test]
fn a_device_with_nothing_takes_nothing_away() {
    let (pc, phone) = (Device::new("pc", &[ONE, TWO]), Device::new("phone", &[ONE, TWO]));
    pc.mark(ONE, A1);
    pc.db.execute("INSERT INTO stars (artist, title, mix_path) VALUES ('a', 'b', '/m')", []).unwrap();
    let before = pc.all();
    assert!(pc.load(&phone.save()).is_empty());
    assert_eq!(pc.all(), before);
    // Nor a tracklist whose drive is out.
    phone.load(&pc.save());
    fs::remove_file(phone.side(ONE)).unwrap();
    assert!(pc.load(&phone.save()).is_empty());
    assert_eq!(pc.text(ONE).as_deref(), Some(A1));
}

#[test]
fn another_edit_of_a_mix_keeps_its_own_times() {
    let pc = Device::new("pc", &[ONE]);
    let mac = Device::new("mac", &[("Rob", "Series", "Visit", 3500.0)]);
    mac.db.execute("UPDATE tracks SET track_no = 1", []).unwrap();
    pc.db.execute("UPDATE tracks SET track_no = 1", []).unwrap();
    pc.mark(ONE, A1);
    mac.mark(ONE, A3);
    assert_eq!(mac.load(&pc.save()), [What::OtherEdit]);
    assert_eq!(mac.text(ONE).as_deref(), Some(A3));
}

#[test]
fn someone_elses_or_an_unknown_file_is_refused() {
    let pc = Device::new("pc", &[ONE]);
    pc.mark(ONE, A1);
    let raw = pc.save();
    assert!(read(&raw, Some("bob")).unwrap_err().contains("someone else"));
    // A phone that has no discography yet can still load its owner's.
    assert!(read(&raw, None).is_ok());
    assert!(read(&raw.replace("\"version\": 1", "\"version\": 2"), None).unwrap_err().contains("newer"));
    assert!(read("{}", None).is_err() && read("<xml>", None).is_err());
}

#[test]
fn playlists_travel_by_name_and_both_are_kept_when_both_changed() {
    let (mut pc, mut phone) = (Device::new("pc", &[ONE, TWO]), Device::new("phone", &[ONE]));
    let (one, two) = (("Rob", "Series", "Visit"), ("Various Artists", "X", "X-02"));
    pc.choose("Night & day", &[one, two]);
    let raw = pc.save();
    assert!(!raw.contains(pc.root.to_str().unwrap()));
    let got = phone.run(&raw, &[], Run::Apply);
    assert_eq!(got.playlists[0].what, What::New);
    assert_eq!(phone.titles("Night & day"), ["Visit", "X-02"], "what isn't here stays in it");
    let file = fs::read_to_string(&got.playlist_paths[0]).unwrap();
    assert!(file.contains("phone/Rob/Series/Visit.mp3") && file.contains("<title>Night &amp; day</title>"));
    phone.reread(&got.playlist_paths);
    assert_eq!(pc.run(&phone.save(), &[], Run::Apply).playlists[0].what, What::Same);

    // Changed on one: taken.
    phone.choose("Night & day", &[two]);
    assert_eq!(pc.run(&phone.save(), &[], Run::Apply).playlists[0].what, What::Updated);
    assert_eq!(pc.titles("Night & day"), ["X-02"]);
    pc.reread(&[]);

    // Changed on both: each has its own, and the other beside it.
    pc.choose("Night & day", &[two, one]);
    phone.choose("Night & day", &[one]);
    let got = pc.run(&phone.save(), &[], Run::Apply);
    assert_eq!(got.playlists[0].what, What::Beside);
    assert_eq!((pc.titles("Night & day"), pc.titles("Night & day (other copy)")), (vec!["X-02".into(), "Visit".into()], vec!["Visit".to_string()]));
    pc.reread(&got.playlist_paths);
    let back = phone.run(&pc.save(), &[], Run::Apply);
    assert_eq!(back.playlists.iter().map(|p| p.what).collect::<Vec<_>>(), [What::New, What::Updated]);
    assert_eq!(phone.titles("Night & day"), ["X-02", "Visit"]);
}

#[test]
fn a_phone_keeps_playlists_by_name_in_its_own_folder() {
    let dir = std::env::temp_dir().join(format!("nplay-own-lists-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    assert!(own_playlists(&dir).is_empty(), "no folder yet");
    let b = keep_playlist(&dir, "Walk", "one").unwrap();
    assert_eq!(keep_playlist(&dir, "walk", "two").unwrap(), b, "the same playlist");
    assert_eq!(fs::read_to_string(&b).unwrap(), "two");
    let out = keep_playlist(&dir, "../../Bus / train", "x").unwrap();
    assert_eq!(Path::new(&out).parent(), Some(dir.as_path()), "never outside it: {out}");
    fs::write(dir.join("note.txt"), "").unwrap();
    assert_eq!(own_playlists(&dir), [out, b]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_playlist_never_lands_on_one_that_was_not_chosen_or_outside_its_folder() {
    let (mut pc, mut phone) = (Device::new("pc", &[ONE]), Device::new("phone", &[ONE]));
    pc.choose("B12", &[("Rob", "Series", "Visit")]);
    phone.choose("B12", &[("Someone", "Else", "Song")]);
    phone.chosen.clear();
    let got = phone.run(&pc.save(), &[], Run::Apply);
    assert!(got.playlist_paths[0].ends_with("B12 (2).xspf"));
    assert_eq!(phone.titles("B12"), ["Song"]);
    assert_eq!(safe_name("../../.bashrc"), "_.._.bashrc");
    assert_eq!((safe_name("/etc/x"), safe_name(" .. ")), ("_etc_x".into(), "Playlist".into()));
}

/// A real library and the folders it points at, read only: NPLAY_TEST_DB (a
/// copy). What is saved, and that an identical copy has nothing new in it.
#[test]
#[ignore]
fn on_a_copied_library() {
    let c = Connection::open(std::env::var("NPLAY_TEST_DB").unwrap()).unwrap();
    c.execute_batch(SCHEMA).unwrap();
    let t = std::time::Instant::now();
    let (raw, saved) = save(&c, &[], None).unwrap();
    println!("{saved:?}, {} KB in {:?}", raw.len() / 1024, t.elapsed());
    if let Ok(out) = std::env::var("NPLAY_TEST_OUT") {
        fs::write(out, &raw).unwrap();
    }
    for p in ["/data/", "/home/", ".mp3", ".flac"] {
        assert!(!raw.contains(p), "a path travelled: {p}");
    }
    let places = Places { replaced: "/nonexistent".into(), playlists: "/nonexistent".into() };
    let file = read(&raw, None).unwrap();
    let out = load(&c, &file, &[], &HashMap::new(), &places, Run::Preview).unwrap();
    for i in &out.tracklists {
        println!("  {:?} {:?} {}", i.what, i.theirs.unwrap(), i.name);
    }
    assert!(out.tracklists.iter().all(|i| i.what == What::Same));
    assert_eq!(out.stars, stars::Merged::default());

    // The same mixes on a device that has them in other folders, and nothing else.
    let other = Device::new("other", &[]);
    let here = tracklists_here(&c).unwrap();
    for (_, t, _) in &here {
        let to = other.root.join(t.path.trim_start_matches('/'));
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(&to, "audio").unwrap();
        c.execute("UPDATE tracks SET path = ?1 WHERE path = ?2", [to.to_str().unwrap(), &t.path]).unwrap();
    }
    c.execute_batch("DELETE FROM stars; DELETE FROM listening_versions; DELETE FROM listening_heads;").unwrap();
    let out = load(&c, &file, &[], &HashMap::new(), &other.places(), Run::Apply).unwrap();
    assert!(out.tracklists.iter().all(|i| i.what == What::New), "{:?}", out.tracklists);
    assert_eq!(out.stars.added.len(), saved.stars);
    for (_, t, text) in &here {
        let to = other.root.join(t.path.trim_start_matches('/')).with_extension("ndj");
        assert_eq!(&fs::read_to_string(&to).unwrap(), text, "{}", to.display());
    }
    println!("{} tracklists arrived exactly as they were", here.len());
}

/// What a file from another device would do to a copied library, as a preview:
/// NPLAY_TEST_DB (a copy) and NPLAY_TEST_FILE.
#[test]
#[ignore]
fn a_file_shown_on_a_copied_library() {
    let c = Connection::open(std::env::var("NPLAY_TEST_DB").unwrap()).unwrap();
    c.execute_batch(SCHEMA).unwrap();
    let raw = fs::read_to_string(std::env::var("NPLAY_TEST_FILE").unwrap()).unwrap();
    for p in ["/data/", "/storage/", "/home/", ".mp3", ".flac"] {
        assert!(!raw.contains(p), "a path travelled: {p}");
    }
    let places = Places { replaced: "/nonexistent".into(), playlists: "/nonexistent".into() };
    let out = load(&c, &read(&raw, None).unwrap(), &[], &HashMap::new(), &places, Run::Preview).unwrap();
    println!("{:?}", out.stars);
    for i in out.tracklists.iter().chain(&out.playlists) {
        println!("  {:?} {:?} {:?} {} {:?}", i.what, i.mine, i.theirs, i.name, i.error);
    }
}
