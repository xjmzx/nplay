use super::*;
use crate::store::Folder;

struct Box_(PathBuf);
impl Drop for Box_ {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Box_ {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("nplay-phone-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("pc")).unwrap();
        fs::create_dir_all(d.join("mounts/mtp:host=Phone_1/Storage/Music")).unwrap();
        Box_(d)
    }
    fn music(&self) -> PathBuf {
        let Cable::Open(s) = find(&self.0.join("mounts")) else { panic!("no phone") };
        fs::create_dir_all(s.join(MUSIC)).unwrap();
        s.join(MUSIC)
    }
    fn album(&self, rel: &str, files: &[(&str, &str)]) -> Album {
        let dir = self.0.join("pc").join(rel);
        fs::create_dir_all(&dir).unwrap();
        let files = files
            .iter()
            .map(|(n, text)| {
                let from = dir.join(n);
                fs::create_dir_all(from.parent().unwrap()).unwrap();
                fs::write(&from, text).unwrap();
                (from, Put { path: place(&Path::new(rel).join(n)), size: text.len() as u64 })
            })
            .collect();
        Album { rel: place(Path::new(rel)), files, absent: vec![], whole: true }
    }
    fn all(&self) -> Vec<String> {
        at_end(&self.music()).list(MUSIC).unwrap().into_keys().filter(|p| p != LIST).collect()
    }
}

/// The phone whose music of nplay's is here.
fn at_end(music: &Path) -> Folder {
    Folder(music.ancestors().nth(4).unwrap().into())
}
fn read(music: &Path) -> Phone {
    Phone::read(&at_end(music)).unwrap()
}

fn choice(add: &[Album], remove: &[&str]) -> Choice {
    Choice {
        add: add.iter().map(|a| (a.rel.clone(), Some(a.clone()))).collect(),
        remove: remove.iter().map(|r| r.to_string()).collect(),
        follows: vec![],
    }
}
/// With a playlist for each name, holding these.
fn following(lists: &[(&str, Option<Vec<Album>>)]) -> Choice {
    let follows = lists
        .iter()
        .map(|(n, a)| Asked { follow: Follow::new("playlist", n, n), albums: a.clone(), missing: 0 })
        .collect();
    Choice { follows, ..Default::default() }
}
fn look(music: &Path, c: &Choice) -> Look {
    read(music).look(c)
}
fn press(music: &Path, c: &Choice) -> Done {
    sync(&at_end(music), read(music), Some(1 << 40), c, &mut |_, _| true).unwrap()
}
fn go(music: &Path, add: &[Album], remove: &[&str]) -> Result<Done, String> {
    let s = at_end(music);
    sync(&s, Phone::read(&s)?, Some(1 << 40), &choice(add, remove), &mut |_, _| true)
}
/// Some tracks of an album, by place.
fn some(a: &Album, which: &[usize]) -> Album {
    Album { files: which.iter().map(|i| a.files[*i].clone()).collect(), whole: false, ..a.clone() }
}

#[test]
fn an_album_goes_over_and_comes_off_again() {
    let b = Box_::new("round");
    let m = b.music();
    fs::create_dir_all(m.join("Mine/Old")).unwrap();
    fs::write(m.join("Mine/Old/a.mp3"), "by hand").unwrap();
    let a = b.album("B12/Time Tourist", &[("01.flac", "one"), ("cover.jpg", "art"), ("CD2/01.flac", "two")]);
    assert_eq!(go(&m, &[a.clone()], &[]).unwrap().added, 2, "tracks");
    assert_eq!(fs::read_to_string(m.join("B12/Time Tourist/CD2/01.flac")).unwrap(), "two");
    let see = look(&m, &choice(&[], &[])).albums;
    assert_eq!(see.iter().map(|x| (x.rel.as_str(), x.tracks, x.ours)).collect::<Vec<_>>(), [
        ("B12/Time Tourist", 2, true),
        ("Mine/Old", 1, false),
    ]);
    assert_eq!(look(&m, &choice(&[a.clone()], &[])).wanted[0].what, "there");
    let d = go(&m, &[], &["B12/Time Tourist", "Mine/Old", "../pc"]).unwrap();
    assert_eq!((d.removed, d.kept), (2, 0), "what was copied by hand isn't nplay's to remove");
    assert_eq!(b.all(), ["Mine/Old/a.mp3"]);
    assert!(!m.join("B12").exists(), "no empty folders left");
    assert!(!m.join(LIST).exists(), "nor an empty list");
    assert!(b.0.join("pc/B12/Time Tourist/01.flac").exists(), "the computer's copy stays");
}

#[test]
fn a_stopped_copy_leaves_no_broken_track_and_is_finished_next_time() {
    let b = Box_::new("stop");
    let m = b.music();
    let a = b.album("A/B", &[("01.mp3", "first"), ("02.mp3", "second")]);
    let mut seen = 0;
    let d = sync(&at_end(&m), read(&m), None, &choice(&[a.clone()], &[]), &mut |_, n| {
        seen += n;
        seen <= 5
    })
    .unwrap();
    assert!(d.stopped);
    assert_eq!(b.all(), ["A/B/01.mp3"], "and no part of the second");
    assert_eq!(look(&m, &choice(&[], &[])).albums[0].missing, 1);
    // The cable pulled out: a part nobody could tidy.
    fs::write(m.join("A/B/02.mp3.nplay-part"), "sec").unwrap();
    let w = look(&m, &choice(&[a.clone()], &[])).wanted;
    assert_eq!((w[0].what, w[0].bytes), ("add", 6), "only what is missing");
    assert!(go(&m, &[a.clone()], &["A/B"]).is_err(), "not both at once");
    go(&m, &[a.clone()], &[]).unwrap();
    assert_eq!(b.all(), ["A/B/01.mp3", "A/B/02.mp3"]);
    fs::write(m.join("A/B/02.mp3.nplay-part"), "sec").unwrap();
    go(&m, &[], &["A/B"]).unwrap();
    assert!(b.all().is_empty(), "a removal takes the parts too: {:?}", b.all());
}

#[test]
fn music_copied_by_hand_is_never_touched() {
    let b = Box_::new("hand");
    let m = b.music();
    fs::create_dir_all(m.join("a/b")).unwrap();
    fs::write(m.join("a/b/01.MP3"), "the phone's own").unwrap();
    let a = b.album("A/B", &[("01.mp3", "first"), ("02.mp3", "second")]);
    assert_eq!(look(&m, &choice(&[a.clone()], &[])).wanted[0].what, "yours", "case aside");
    assert_eq!(go(&m, &[a], &[]).unwrap().added, 0);
    assert_eq!(b.all(), ["a/b/01.MP3"]);

    // One of nplay's that was changed there since.
    let c = b.album("C", &[("01.mp3", "first"), ("02.mp3", "second")]);
    go(&m, &[c], &[]).unwrap();
    fs::write(m.join("C/01.mp3"), "another recording").unwrap();
    assert_eq!(go(&m, &[], &["C"]).unwrap().kept, 1);
    assert_eq!(b.all(), ["C/01.mp3", "a/b/01.MP3"]);
}

#[test]
fn a_full_phone_or_an_unreadable_list_changes_nothing() {
    let b = Box_::new("full");
    let m = b.music();
    let a = b.album("A/B", &[("01.mp3", "first")]);
    go(&m, &[a.clone()], &[]).unwrap();
    let c = b.album("C", &[("01.mp3", "first")]);
    assert!(sync(&at_end(&m), read(&m), Some(10), &choice(&[c.clone()], &["A/B"]), &mut |_, _| true).is_err());
    assert_eq!(b.all(), ["A/B/01.mp3"], "not even the removal");
    fs::write(m.join(LIST), "{ half").unwrap();
    assert!(go(&m, &[c], &["A/B"]).is_err() && Phone::read(&at_end(&m)).is_err());
    assert_eq!(b.all(), ["A/B/01.mp3"]);
}

#[test]
fn a_list_from_the_phone_never_leads_outside_its_music() {
    let b = Box_::new("out");
    let m = b.music();
    fs::write(b.0.join("pc/keep.mp3"), "keep").unwrap();
    let mut l = List::default();
    let up = Put { path: "../../../../../../../../pc/keep.mp3".into(), size: 4 };
    let abs = Put { path: b.0.join("pc/keep.mp3").to_string_lossy().into(), size: 4 };
    l.albums.insert("x".into(), vec![up, abs]);
    write_list(&at_end(&m), &mut l).unwrap();
    go(&m, &[], &["x"]).unwrap();
    assert!(b.0.join("pc/keep.mp3").exists());
}

#[test]
fn names_android_refuses_are_changed() {
    assert_eq!(place(Path::new("Who?/A: B.../01 \"x\".mp3")), "Who_/A_ B___/01 _x_.mp3");
    assert_eq!(place(Path::new("../Móatún 7/Planet µ")), "Móatún 7/Planet µ");
}

#[test]
fn a_phone_that_shares_nothing_is_told_apart_from_none() {
    let b = Box_::new("closed");
    fs::create_dir_all(b.0.join("shut/mtp:host=Phone_1")).unwrap();
    assert!(matches!(find(&b.0.join("shut")), Cable::Closed));
    assert!(matches!(find(&b.0.join("nothing")), Cable::None));
}

#[test]
fn an_album_with_a_merged_copy_goes_over_as_it_is_listed() {
    let top = std::env::temp_dir().join(format!("nplay-phone-copies-{}", std::process::id()));
    let _ = fs::remove_dir_all(&top);
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch(crate::SCHEMA).unwrap();
    let (kept, copy) = (top.join("main/A/X"), top.join("other/A/X (Deluxe)"));
    let file = |dir: &Path, name: &str| {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(name), name).unwrap();
        dir.join(name).to_string_lossy().into_owned()
    };
    for (id, dir, into) in [(1, &kept, None), (2, &copy, Some(1))] {
        c.execute(
            "INSERT INTO albums (id, artist, album, dir, merged_into) VALUES (?1, 'A', 'X', ?2, ?3)",
            rusqlite::params![id, dir.to_str(), into],
        )
        .unwrap();
    }
    for (album, path, spare) in [
        (1, file(&kept, "01 One.mp3"), 0),
        (1, file(&kept, "02 Mix.mp3"), 0),
        (2, file(&copy, "01 One.mp3"), 1),
        (2, file(&copy, "02 mix.mp3"), 0),
        (2, file(&copy, "03 More.mp3"), 0),
    ] {
        c.execute("INSERT INTO tracks (album_id, title, path, spare) VALUES (?1, '', ?2, ?3)", rusqlite::params![album, path, spare]).unwrap();
    }
    c.execute("UPDATE albums SET cover_path = ?1 WHERE id = 2", [file(&copy, "cover.jpg")]).unwrap();
    let source = |n: &str| crate::LibrarySource {
        name: n.into(), path: top.join(n).to_string_lossy().into_owned(), primary: n == "main", exists: true, covers: None,
    };
    let dir = kept.to_string_lossy().into_owned();
    let got = crate::phone_album(&c, &[source("main"), source("other")], &dir, None).unwrap().unwrap();
    let paths: Vec<_> = got.files.iter().map(|f| f.1.path.as_str()).collect();
    assert_eq!(got.rel, "A/X");
    // Neither "02" is taken for the other, and the phone ignores case.
    assert_eq!(paths, ["A/X/01 One.mp3", "A/X/02 Mix.mp3", "A/X/02 mix (2).mp3", "A/X/03 More.mp3", "A/X/cover.jpg"]);
    assert_eq!(got.files[2].0, copy.join("02 mix.mp3"));

    // Single tracks keep the names they have there, and bring the cover. One
    // that isn't listed goes too if a playlist names it.
    let only = |paths: &[PathBuf]| {
        let only = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let a = crate::phone_album(&c, &[source("main"), source("other")], &kept.to_string_lossy(), Some(&only)).unwrap();
        a.map(|a| a.files.into_iter().map(|f| f.1.path).collect::<Vec<_>>())
    };
    assert_eq!(only(&[copy.join("02 mix.mp3")]).unwrap(), ["A/X/02 mix (2).mp3", "A/X/cover.jpg"]);
    assert_eq!(only(&[copy.join("01 One.mp3")]).unwrap(), ["A/X/01 One (2).mp3", "A/X/cover.jpg"]);
    assert_eq!(only(&[copy.join("gone.mp3")]), None);
    // On a drive that isn't there: known, but not to be copied.
    fs::remove_file(kept.join("01 One.mp3")).unwrap();
    let got = crate::phone_album(&c, &[source("main"), source("other")], &kept.to_string_lossy(), None).unwrap().unwrap();
    assert_eq!((got.files.len(), got.absent), (4, vec!["A/X/01 One.mp3".to_string()]));
    let _ = fs::remove_dir_all(&top);
}

#[test]
fn a_changed_playlist_shows_and_does_what_changed() {
    let b = Box_::new("list");
    let m = b.music();
    let a = b.album("A/X", &[("01.mp3", "one"), ("02.mp3", "two"), ("cover.jpg", "art")]);
    let c = b.album("B/Y", &[("01.mp3", "three"), ("cover.jpg", "art")]);
    let first = following(&[("mix", Some(vec![some(&a, &[0, 2]), some(&c, &[0, 1])]))]);
    let l = look(&m, &first);
    assert_eq!((l.add.tracks, l.follows[0].add.tracks, l.changes), (2, 2, true));
    assert_eq!(press(&m, &first).added, 2);
    assert_eq!(b.all(), ["A/X/01.mp3", "A/X/cover.jpg", "B/Y/01.mp3", "B/Y/cover.jpg"]);
    assert!(!look(&m, &first).changes, "a second press changes nothing");

    // One track out, another in.
    let then = following(&[("mix", Some(vec![some(&a, &[0, 1, 2])]))]);
    let l = look(&m, &then);
    assert_eq!((l.follows[0].add.tracks, l.follows[0].remove.tracks), (1, 1));
    let d = press(&m, &then);
    assert_eq!((d.added, d.removed), (1, 1));
    assert_eq!(b.all(), ["A/X/01.mp3", "A/X/02.mp3", "A/X/cover.jpg"]);
    assert!(!look(&m, &then).changes);

    // No longer followed.
    assert_eq!(look(&m, &following(&[])).remove.tracks, 2);
    press(&m, &following(&[]));
    assert!(b.all().is_empty() && !m.join(LIST).exists());
}

#[test]
fn a_track_wanted_twice_stays_until_nobody_wants_it() {
    let b = Box_::new("twice");
    let m = b.music();
    let a = b.album("A/X", &[("01.mp3", "one"), ("02.mp3", "two")]);
    let (one, all) = (Some(vec![some(&a, &[0])]), Some(vec![a.clone()]));
    press(&m, &following(&[("one", one.clone()), ("all", all.clone())]));
    press(&m, &following(&[("one", one.clone())]));
    assert_eq!(b.all(), ["A/X/01.mp3"]);

    // Also put there by hand: then it outlives the playlist.
    let both = Choice { add: vec![("x".into(), Some(a.clone()))], ..following(&[("one", one.clone())]) };
    press(&m, &both);
    let l = look(&m, &following(&[("one", one.clone())]));
    assert!(l.albums[0].picked && l.albums[0].wanted_by == ["one"] && !l.changes);
    press(&m, &following(&[]));
    assert_eq!(b.all(), ["A/X/01.mp3", "A/X/02.mp3"]);

    // Taken off by hand, and still in the playlist.
    press(&m, &following(&[("one", one.clone())]));
    press(&m, &Choice { remove: vec!["A/X".into()], ..following(&[("one", one.clone())]) });
    assert_eq!(b.all(), ["A/X/01.mp3"]);
    // Nothing to copy, and yet to be remembered.
    let l = look(&m, &Choice { add: vec![("t".into(), Some(some(&a, &[0])))], ..following(&[("one", one)]) });
    assert!(l.wanted[0].what == "stays" && l.changes && l.add.bytes == 0);
}

#[test]
fn what_cannot_be_read_here_keeps_its_music_there() {
    let b = Box_::new("lost");
    let m = b.music();
    let a = b.album("A/X", &[("01.mp3", "one"), ("02.mp3", "two")]);
    press(&m, &following(&[("mix", Some(vec![a.clone()]))]));
    let l = look(&m, &following(&[("mix", None)]));
    assert!(l.follows[0].lost && !l.changes && l.follows[0].tracks == 2);
    assert_eq!(press(&m, &following(&[("mix", None)])).removed, 0);
    // A drive that isn't mounted.
    let away = Album { files: vec![], absent: a.files.iter().map(|f| f.1.path.clone()).collect(), ..a.clone() };
    let c = following(&[("mix", Some(vec![away]))]);
    assert!(!look(&m, &c).changes);
    press(&m, &c);
    assert_eq!(b.all(), ["A/X/01.mp3", "A/X/02.mp3"]);
}

#[test]
fn a_playlist_leaves_what_was_copied_by_hand_alone() {
    let b = Box_::new("handlist");
    let m = b.music();
    fs::create_dir_all(m.join("A/X")).unwrap();
    fs::write(m.join("A/X/01.mp3"), "the phone's own").unwrap();
    let a = b.album("A/X", &[("01.mp3", "one"), ("02.mp3", "two")]);
    let c = following(&[("mix", Some(vec![a]))]);
    assert_eq!(press(&m, &c).added, 1);
    assert!(!look(&m, &c).changes);
    press(&m, &following(&[]));
    assert_eq!(b.all(), ["A/X/01.mp3"]);
    assert_eq!(fs::read_to_string(m.join("A/X/01.mp3")).unwrap(), "the phone's own");
}

#[test]
fn a_stopped_change_is_finished_by_the_next_sync() {
    let b = Box_::new("stoplist");
    let m = b.music();
    let (a, c) = (b.album("A", &[("01.mp3", "one")]), b.album("C", &[("01.mp3", "two"), ("02.mp3", "three")]));
    press(&m, &following(&[("mix", Some(vec![a]))]));
    let then = following(&[("mix", Some(vec![c]))]);
    let mut n = 0;
    let d = sync(&at_end(&m), read(&m), None, &then, &mut |_, _| {
        n += 1;
        n < 3
    })
    .unwrap();
    assert!(d.stopped);
    assert_eq!(b.all(), ["C/01.mp3"]);
    assert_eq!(press(&m, &then).added, 1);
    assert_eq!(b.all(), ["C/01.mp3", "C/02.mp3"]);
    assert!(!look(&m, &then).changes);
}

#[test]
fn a_list_from_before_playlists_is_all_by_hand() {
    let b = Box_::new("old");
    let m = b.music();
    fs::create_dir_all(m.join("A")).unwrap();
    fs::write(m.join("A/01.mp3"), "one").unwrap();
    fs::write(m.join(LIST), r#"{"kind":"nplay-phone","version":1,"albums":{"A":[{"path":"A/01.mp3","size":3}]}}"#).unwrap();
    let l = look(&m, &choice(&[], &[]));
    assert!(l.albums[0].picked && l.albums[0].ours && !l.changes);
}

#[test]
fn the_phones_own_music_folder_is_only_read() {
    let b = Box_::new("own");
    let m = b.music();
    let hand = m.ancestors().nth(4).unwrap().join(HAND);
    fs::create_dir_all(hand.join("a/x")).unwrap();
    fs::write(hand.join("a/x/01.MP3"), "the phone's own").unwrap();
    let a = b.album("A/X", &[("01.mp3", "one"), ("02.mp3", "two")]);
    let l = look(&m, &choice(&[a.clone()], &["a/x"]));
    assert!(!l.albums[0].ours && l.wanted[0].what == "yours" && !l.changes);
    let c = following(&[("mix", Some(vec![a]))]);
    assert_eq!(press(&m, &c).added, 1, "only the one that isn't there");
    assert!(!look(&m, &c).changes);
    press(&m, &following(&[]));
    assert!(b.all().is_empty() && hand.join("a/x/01.MP3").exists());
}
