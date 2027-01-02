use super::*;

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
        match find(&self.0.join("mounts")) {
            Cable::Open(m) => m,
            _ => panic!("no phone"),
        }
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
        Album { rel: place(Path::new(rel)), files }
    }
    fn all(&self) -> Vec<String> {
        files(&self.music()).into_keys().filter(|p| p != LIST).collect()
    }
}

fn go(music: &Path, add: &[Album], remove: &[&str]) -> Result<Done, String> {
    let remove: Vec<String> = remove.iter().map(|r| r.to_string()).collect();
    sync(music, Some(1 << 40), add, &remove, &mut |_, _| true)
}

#[test]
fn an_album_goes_over_and_comes_off_again() {
    let b = Box_::new("round");
    let m = b.music();
    fs::create_dir_all(m.join("Mine/Old")).unwrap();
    fs::write(m.join("Mine/Old/a.mp3"), "by hand").unwrap();
    let a = b.album("B12/Time Tourist", &[("01.flac", "one"), ("cover.jpg", "art"), ("CD2/01.flac", "two")]);
    assert_eq!(go(&m, &[a.clone()], &[]).unwrap().added, 1);
    assert_eq!(fs::read_to_string(m.join("B12/Time Tourist/CD2/01.flac")).unwrap(), "two");
    let see = on_phone(&m).unwrap();
    assert_eq!(see.iter().map(|x| (x.rel.as_str(), x.tracks, x.ours)).collect::<Vec<_>>(), [
        ("B12/Time Tourist", 2, true),
        ("Mine/Old", 1, false),
    ]);
    assert_eq!(wanted(&m, &[(a.rel.clone(), Some(a.clone()))]).unwrap()[0].what, "there");
    let d = go(&m, &[], &["B12/Time Tourist", "Mine/Old", "../pc"]).unwrap();
    assert_eq!((d.removed, d.kept), (1, 0), "what was copied by hand isn't nplay's to remove");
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
    let d = sync(&m, None, &[a.clone()], &[], &mut |_, n| {
        seen += n;
        seen <= 5
    })
    .unwrap();
    assert!(d.stopped);
    assert_eq!(b.all(), ["A/B/01.mp3"], "and no part of the second");
    assert_eq!(on_phone(&m).unwrap()[0].missing, 1);
    // The cable pulled out: a part nobody could tidy.
    fs::write(m.join("A/B/02.mp3.nplay-part"), "sec").unwrap();
    let w = wanted(&m, &[(a.rel.clone(), Some(a.clone()))]).unwrap();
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
    assert_eq!(wanted(&m, &[(a.rel.clone(), Some(a.clone()))]).unwrap()[0].what, "yours", "case aside");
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
    assert!(sync(&m, Some(10), &[c.clone()], &["A/B".into()], &mut |_, _| true).is_err());
    assert_eq!(b.all(), ["A/B/01.mp3"], "not even the removal");
    fs::write(m.join(LIST), "{ half").unwrap();
    assert!(go(&m, &[c], &["A/B"]).is_err() && on_phone(&m).is_err());
    assert_eq!(b.all(), ["A/B/01.mp3"]);
}

#[test]
fn a_list_from_the_phone_never_leads_outside_its_music() {
    let b = Box_::new("out");
    let m = b.music();
    fs::write(b.0.join("pc/keep.mp3"), "keep").unwrap();
    let mut l = List::default();
    let up = Put { path: "../../../../pc/keep.mp3".into(), size: 4 };
    let abs = Put { path: b.0.join("pc/keep.mp3").to_string_lossy().into(), size: 4 };
    l.albums.insert("x".into(), vec![up, abs]);
    write_list(&m, &mut l).unwrap();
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
    let got = crate::phone_albums(&c, &[source("main"), source("other")], &[dir]).unwrap().remove(0).1.unwrap();
    let paths: Vec<_> = got.files.iter().map(|f| f.1.path.as_str()).collect();
    assert_eq!(got.rel, "A/X");
    // Neither "02" is taken for the other, and the phone ignores case.
    assert_eq!(paths, ["A/X/01 One.mp3", "A/X/02 Mix.mp3", "A/X/02 mix (2).mp3", "A/X/03 More.mp3", "A/X/cover.jpg"]);
    assert_eq!(got.files[2].0, copy.join("02 mix.mp3"));
    let _ = fs::remove_dir_all(&top);
}
