use super::*;
use crate::store::Folder;
use std::path::PathBuf;
use crate::stars::{self, Said};

const MIX: &str = "a - one\nb - two\nc - three\n";

/// A device with one mix, and its own copy of what ndisc writes.
struct Side {
    top: PathBuf,
    db: Connection,
}
impl Drop for Side {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}
impl Side {
    fn new(name: &str) -> Self {
        let top = std::env::temp_dir().join(format!("nplay-share-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("music")).unwrap();
        fs::create_dir_all(top.join("shared")).unwrap();
        let db = Connection::open_in_memory().unwrap();
        for s in [crate::SCHEMA, stars::SCHEMA, listening::SCHEMA] {
            db.execute_batch(s).unwrap();
        }
        let track = top.join("music/Mix.mp3");
        fs::write(&track, "audio").unwrap();
        db.execute("INSERT INTO albums (artist, album, dir) VALUES ('Rob', 'Series', 'd')", []).unwrap();
        db.execute("INSERT INTO tracks (album_id, title, path, duration) VALUES (1, 'Mix', ?1, 3600.0)", [track.to_str()]).unwrap();
        Side { top, db }
    }
    fn shared(&self) -> PathBuf {
        self.top.join("shared")
    }
    fn places(&self) -> Places {
        Places { replaced: self.top.join("replaced"), playlists: self.top.join("lists") }
    }
    fn star(&self, title: &str) {
        let s: Said = serde_json::from_value(serde_json::json!({
            "artist": "A", "title": title, "mixArtist": "Rob", "mixTitle": "Mix", "on": true, "starredAt": 5, "changedAt": 5
        }))
        .unwrap();
        stars::merge(&self.db, &[s], 9).unwrap();
    }
    fn stars(&self) -> usize {
        stars::said(&self.db).unwrap().0.iter().filter(|s| s.on).count()
    }
    fn mark(&self, text: &str) {
        fs::write(self.top.join("music/Mix.ndj"), text).unwrap();
    }
    fn text(&self) -> String {
        fs::read_to_string(self.top.join("music/Mix.ndj")).unwrap_or_default()
    }
    fn discography(&self, whose: &str, at: i64) {
        let text = format!(r#"{{"version":2,"generatedAt":{at},"discography":{{"id":"{whose}"}},"roots":{{}},"releases":[]}}"#);
        fs::write(self.shared().join("catalogue.json"), text).unwrap();
        fs::write(self.shared().join("cover-marks.json"), r#"{"releases":[]}"#).unwrap();
    }
}

/// The computer, the phone, and nplay's folder on it.
struct Pair {
    pc: Side,
    phone: Side,
    store: Folder,
    dir: PathBuf,
}
impl Pair {
    fn new(name: &str) -> Self {
        let (pc, phone) = (Side::new(&format!("{name}-pc")), Side::new(&format!("{name}-phone")));
        let store = Folder(phone.top.join("storage"));
        let dir = store.0.join(OURS);
        fs::create_dir_all(&dir).unwrap();
        pc.discography("me", 5);
        Pair { pc, phone, store, dir }
    }
    fn look(&self) -> Look {
        let p = &self.pc;
        look(&p.db, &self.store, &p.shared(), &p.top.join("copy.json"), &p.places(), &[]).unwrap()
    }
    /// The phone is opened.
    fn open(&self) -> Option<Taken> {
        let p = &self.phone;
        let t = take(&p.db, &self.store, &p.shared(), &p.top.join("small"), &p.places(), &[]).unwrap();
        leave(&p.db, &self.store, &p.shared(), &[]).unwrap();
        t
    }
    /// Sync is pressed on the computer.
    fn sync(&self, choices: &[(String, &str)]) -> bool {
        let p = &self.pc;
        let raw = fs::read_to_string(self.look().path.unwrap()).unwrap();
        let choices = choices.iter().map(|(k, v)| (k.clone(), v.to_string())).collect();
        let file = listening::read(&raw, Some("me")).unwrap();
        listening::load(&p.db, &file, &[], &choices, &p.places(), Run::Apply).unwrap();
        send(&p.db, &self.store, &p.shared(), &[]).unwrap()
    }
    fn files(&self) -> usize {
        fs::read_dir(&self.dir).unwrap().count()
    }
}

#[test]
fn a_star_made_on_each_side_is_on_both_after_one_press() {
    let p = Pair::new("stars");
    assert!(!p.look().ready, "nplay was never opened on the phone");
    p.phone.star("One");
    p.pc.star("Two");
    p.pc.mark(MIX);
    p.open();
    let l = p.look();
    assert!(l.ready && l.send);
    assert_eq!(l.listening.unwrap().stars.added, ["A - One"]);
    assert_eq!(p.pc.stars(), 1, "looking changes nothing");
    assert!(p.sync(&[]));
    assert_eq!(p.pc.stars(), 2);
    assert!(!p.look().send, "on its way");
    let t = p.open().unwrap();
    assert!(t.error.is_none() && !t.scan);
    assert_eq!((p.phone.stars(), p.phone.text().as_str()), (2, MIX));

    // Again, with nothing new: nothing is written on either side.
    let l = p.look();
    assert!(!l.send && l.listening.unwrap().stars.added.is_empty());
    assert!(!p.sync(&[]));
    assert!(p.open().is_none());
    assert_eq!(p.files(), 1, "only what the phone left");
}

#[test]
fn a_question_is_asked_once_on_the_computer() {
    let p = Pair::new("ask");
    p.pc.mark(MIX);
    p.open();
    p.sync(&[]);
    p.open();
    let (here, there) = ("[00:01.00]a - one\nb - two\nc - three\n", "[00:09.00]a - one\nb - two\nc - three\n");
    p.pc.mark(here);
    p.phone.mark(there);
    p.open();
    let item = p.look().listening.unwrap().tracklists.remove(0);
    assert_eq!(item.what, listening::What::Ask);
    // Left for later: each keeps its own, and it is asked again.
    p.sync(&[]);
    p.open();
    assert_eq!((p.pc.text().as_str(), p.phone.text().as_str()), (here, there));
    assert_eq!(p.look().listening.unwrap().tracklists[0].what, listening::What::Ask);
    p.sync(&[(item.key, "theirs")]);
    p.open();
    assert_eq!((p.pc.text().as_str(), p.phone.text().as_str()), (there, there));
    assert_eq!(p.look().listening.unwrap().tracklists[0].what, listening::What::Same);
}

#[test]
fn the_phone_marks_between_the_two_halves_of_a_sync_are_kept() {
    let p = Pair::new("between");
    p.pc.mark(MIX);
    p.open();
    p.sync(&[]);
    p.open();
    p.pc.mark("a - one\nb - two\n[00:30.00]c - three\n");
    p.sync(&[]);
    p.phone.mark("[00:01.00]a - one\nb - two\nc - three\n");
    p.phone.star("Late");
    p.open();
    assert!(p.phone.text().contains("[00:01.00]a - one") && p.phone.text().contains("[00:30.00]c - three"), "{}", p.phone.text());
    p.sync(&[]);
    assert_eq!((p.pc.text(), p.pc.stars()), (p.phone.text(), 1));
}

#[test]
fn the_discography_goes_over_when_it_has_changed() {
    let p = Pair::new("disc");
    p.open();
    assert_eq!(p.look().discography, "send");
    let bring = |whose: &str, at: i64| {
        p.pc.discography(whose, at);
        let s = p.pc.shared();
        let text = |n: &str| fs::read_to_string(s.join(n)).unwrap();
        let file = serde_json::json!({ "kind": "nplay-discography", "version": 1,
            "catalogue": text("catalogue.json"), "coverMarks": text("cover-marks.json"), "covers": { "7": "YWJj" } });
        put(&p.store, DISCOGRAPHY, &stamp(&s).unwrap().hash, &file.to_string()).unwrap();
    };
    bring("me", 6);
    assert_eq!(p.look().discography, "waiting");
    assert!(p.open().unwrap().discography);
    assert_eq!(p.look().discography, "same");
    assert!(p.phone.top.join("small/7.jpg").exists());
    p.pc.discography("me", 4);
    assert_eq!(p.look().discography, "newer");

    // Somebody else's: refused on the phone, and said on the computer.
    bring("bob", 9);
    assert!(p.open().unwrap().error.is_some());
    let l = p.look();
    assert_eq!(l.discography, "other");
    assert!(l.error.is_some() && l.listening.is_none() && !l.send);
}

#[test]
fn a_file_that_was_cut_off_is_not_taken_for_one() {
    let p = Pair::new("cut");
    fs::write(p.dir.join("from-computer-abc.json.part"), "{").unwrap();
    assert!(p.open().is_none());
    fs::write(p.dir.join("from-computer-abc.json"), "{ half").unwrap();
    assert!(p.open().unwrap().error.is_some());
    assert!(p.look().error.is_some() && p.look().send, "it is sent again");
    p.sync(&[]);
    assert!(p.open().unwrap().error.is_none());
    assert!(p.look().error.is_none());
    ask_for_scan(&p.store).unwrap();
    assert!(p.open().unwrap().scan);
    assert!(p.open().is_none(), "once");
}

#[test]
fn a_look_and_a_sync_at_once_wait_for_each_other() {
    let p = Pair::new("atonce");
    p.phone.star("One");
    p.open();
    // As the app has it: a file, with a line of its own for each command.
    let file = p.pc.top.join("library.db");
    p.pc.db.execute("VACUUM INTO ?1", [file.to_str()]).unwrap();
    let places = p.pc.places();
    let line = || {
        let c = Connection::open(&file).unwrap();
        c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;").unwrap();
        c
    };
    let raw = fs::read_to_string(p.look().path.unwrap()).unwrap();
    line();
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                let (c, f) = (line(), listening::read(&raw, Some("me")).unwrap());
                for run in [Run::Preview, Run::Apply].into_iter().cycle().take(20) {
                    listening::load(&c, &f, &[], &HashMap::new(), &places, run).unwrap();
                    listening::save(&c, &[], None).unwrap();
                }
            });
        }
    });
}
