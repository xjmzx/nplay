use super::*;

struct Home {
    top: PathBuf,
    pc: Keys,
    phone: Arc<Keys>,
    wait: Option<Listener>,
    at: SocketAddr,
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}
impl Home {
    fn new(name: &str) -> Self {
        let top = std::env::temp_dir().join(format!("nplay-wifi-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("phone/Music")).unwrap();
        fs::create_dir_all(top.join("phone").join(MUSIC)).unwrap();
        let (pc, phone) = (Keys::open(top.join("pc.json")).unwrap(), Arc::new(Keys::open(top.join("phone.json")).unwrap()));
        let mut h = Home { top, pc, phone, wait: None, at: "127.0.0.1:1".parse().unwrap() };
        h.open();
        h
    }
    /// The phone's Sync window is opened, closing the last one.
    fn open(&mut self) {
        self.wait = None;
        let l = Listener::start(self.phone.clone(), self.top.join("phone"), "Phone", 0).unwrap();
        self.at = format!("127.0.0.1:{}", l.port).parse().unwrap();
        self.wait = Some(l);
    }
    fn code(&self) -> String {
        self.wait.as_ref().unwrap().now().code
    }
    fn pair(&self, code: &str) -> Result<Remote, String> {
        pair(&self.pc, code, Some(&self.at.to_string()), "Computer")
    }
    fn again(&self, keys: &Keys) -> io::Result<Remote> {
        Remote::known(keys, &self.pc.peers()[0], self.at, Duration::from_secs(1))
    }
    fn on_phone(&self, path: &str) -> PathBuf {
        self.top.join("phone").join(path)
    }
}

#[test]
fn a_computer_is_paired_once_and_known_from_then_on() {
    let mut h = Home::new("pair");
    let code = h.code();
    // As somebody types it.
    let typed = code.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l");
    let r = h.pair(&typed).unwrap();
    assert_eq!((r.peer.name.as_str(), h.phone.peers()[0].name.as_str()), ("Phone", "Computer"));
    assert_ne!(h.code(), code, "a code is good for one");
    assert!(h.pair(&code).is_err());
    assert!(r.alive());

    h.open();
    assert!(!r.alive(), "closed with the window");
    let back = Keys::open(h.top.join("pc.json")).unwrap();
    let r = h.again(&back).unwrap();
    assert!(r.alive() && h.wait.as_ref().unwrap().now().connected.len() == 1);

    // Forgotten on the phone: cut off at once, and not let in again.
    h.wait.as_ref().unwrap().forget(&h.phone.peers()[0].key).unwrap();
    assert!(!r.alive() && h.again(&back).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(h.top.join("pc.json")).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn a_stranger_gets_no_answer_and_few_guesses() {
    let h = Home::new("stranger");
    let code = h.code();
    h.pair(&code).unwrap();
    let other = Keys::open(h.top.join("other.json")).unwrap();
    assert!(h.again(&other).is_err(), "knows the phone's key, but isn't known");
    // Nothing at all comes back.
    for how in [KNOWN, PAIR] {
        let mut s = connect(h.at, Duration::from_secs(1), how).unwrap();
        put_piece(&mut s, &[7; 96]).unwrap();
        let mut got = Vec::new();
        let _ = s.read_to_end(&mut got);
        assert!(got.is_empty());
    }
    let code = h.code();
    for _ in 0..TRIES {
        assert!(h.pair("0000-0000").is_err());
    }
    assert_ne!(h.code(), code);
    assert!(h.pair(&code).is_err(), "the right one, too late");
    assert!(h.pair("short").err().unwrap().contains('8'));
}

#[test]
fn only_nplays_folder_can_be_changed() {
    let h = Home::new("bounds");
    fs::write(h.on_phone("Music/mine.mp3"), "mine").unwrap();
    fs::write(h.on_phone("secret"), "secret").unwrap();
    h.pair(&h.code()).unwrap();
    let try_ = |f: &dyn Fn(&Remote) -> bool| assert!(f(&h.again(&h.pc).unwrap()));
    try_(&|r| r.list(HAND).unwrap() == BTreeMap::from([("mine.mp3".to_string(), 4)]));
    for p in ["Music/mine.mp3", "secret", "/etc/passwd", "Android/media/uk.fizx.nplay/../../../secret", "Android/media/uk.fizx.nplay", ""] {
        try_(&|r| r.read(p).is_err());
        try_(&|r| r.write(p, b"x").is_err());
        try_(&|r| r.remove(p).is_err());
        try_(&|r| r.put(&h.top.join("pc.json"), p, 1, &mut |_| true).is_err());
    }
    for d in ["", ".", "Android", ".."] {
        try_(&|r| r.list(d).is_err());
        try_(&|r| r.names(d).is_err());
        try_(&|r| r.tidy(MUSIC, d).is_err());
    }
    assert_eq!(fs::read_to_string(h.on_phone("secret")).unwrap(), "secret");
}

#[test]
fn files_go_over_whole_or_not_at_all() {
    let h = Home::new("files");
    let r = h.pair(&h.code()).unwrap();
    let from = h.top.join("song");
    let big: Vec<u8> = (0..3_500_000u32).map(|i| (i * 7 / 3) as u8).collect();
    fs::write(&from, &big).unwrap();
    let to = format!("{MUSIC}/A/01.flac");
    let n = big.len() as u64;
    let all = |r: &Remote| r.list(MUSIC).unwrap();

    let mut seen = 0;
    let e = r.put(&from, &to, n, &mut |k| { seen += k; seen < 2_000_000 }).unwrap_err();
    assert!(e == STOPPED && all(&r).is_empty() && r.alive(), "stopped, and the line goes on");
    // Shorter than it was said to be.
    assert!(r.put(&from, &to, n + 5, &mut |_| true).unwrap_err().contains("changed"));
    assert!(all(&r).is_empty() && r.alive());
    // The phone can't keep it, and says why.
    fs::write(h.on_phone(&format!("{MUSIC}/file")), "").unwrap();
    assert!(r.put(&from, &format!("{MUSIC}/file/01"), n, &mut |_| true).unwrap_err().contains("folder"));
    assert!(r.alive());
    r.remove(&format!("{MUSIC}/file")).unwrap();

    r.put(&from, &to, n, &mut |_| true).unwrap();
    assert!(fs::read(h.on_phone(&to)).unwrap() == big);
    assert!(r.read(&to).unwrap().unwrap() == big);
    fs::write(&from, "").unwrap();
    r.put(&from, &format!("{MUSIC}/A/empty"), 0, &mut |_| true).unwrap();
    assert_eq!(r.size(&format!("{MUSIC}/A/empty")).unwrap(), Some(0));
    assert_eq!((r.size(&format!("{OURS}/no")).unwrap(), r.read(&format!("{OURS}/no")).unwrap()), (None, None));
    r.write(&format!("{OURS}/x.json"), &big).unwrap();
    assert_eq!(r.names(OURS).unwrap()[0].0, "x.json");
    assert!(r.free().unwrap() > 0);

    // The window closed in the middle of a file.
    fs::write(&from, &big).unwrap();
    let wait = Mutex::new(h.wait.as_ref().map(|w| w.desk.clone()));
    let e = r.put(&from, &format!("{MUSIC}/A/02.flac"), n, &mut |_| {
        if let Some(d) = wait.lock().unwrap().take() {
            d.lines.lock().unwrap().values().for_each(|l| drop(l.0.shutdown(Shutdown::Both)));
        }
        true
    });
    assert!(e.unwrap_err().contains("lost") && !r.alive());
    std::thread::sleep(Duration::from_millis(300));
    let r = h.again(&h.pc).unwrap();
    assert_eq!(all(&r).into_keys().collect::<Vec<_>>(), ["A/01.flac", "A/empty"], "no part left");
}

#[test]
fn the_same_sync_runs_over_it() {
    use crate::phone::{place, sync, Album, Asked, Choice, Follow, Phone, Put};
    let h = Home::new("sync");
    let r = h.pair(&h.code()).unwrap();
    let files = ["01.mp3", "02.mp3"].map(|n| {
        fs::write(h.top.join(n), n).unwrap();
        (h.top.join(n), Put { path: place(&Path::new("A/X").join(n)), size: 6 })
    });
    let list = |n: usize| Choice {
        follows: vec![Asked {
            follow: Follow::new("playlist", "mix", "mix"),
            albums: Some(vec![Album { rel: "A/X".into(), files: files[..n].to_vec(), absent: vec![], whole: false }]),
            missing: 0,
        }],
        ..Default::default()
    };
    let press = |c: &Choice| sync(&r, Phone::read(&r).unwrap(), r.free(), c, &mut |_, _| true).unwrap();
    assert_eq!(press(&list(2)).added, 2);
    assert!(!Phone::read(&r).unwrap().look(&list(2)).changes);
    assert_eq!(press(&list(1)).removed, 1);
    assert_eq!(press(&Choice::default()).removed, 1);
    assert_eq!(fs::read_dir(h.on_phone(MUSIC)).unwrap().count(), 0, "nothing left, not even the list");
}

#[test]
fn only_the_home_network_is_searched() {
    let all = neighbours(Ipv4Addr::new(10, 0, 5, 9), 16);
    assert_eq!((all.len(), all[0]), (253, Ipv4Addr::new(10, 0, 5, 1)));
    assert!(all.iter().all(|a| a.octets()[..3] == [10, 0, 5] && a.octets()[3] != 9));
    assert_eq!(neighbours(Ipv4Addr::new(10, 0, 5, 9), 30), [Ipv4Addr::new(10, 0, 5, 10)]);
}

/// With a phone at home whose Sync window is open: one file there and off again.
/// `NPLAY_CODE=… NPLAY_FILE=… cargo test a_real_phone -- --ignored --nocapture`
#[test]
#[ignore]
fn a_real_phone() {
    let (code, file) = (std::env::var("NPLAY_CODE").unwrap(), PathBuf::from(std::env::var("NPLAY_FILE").unwrap()));
    let top = std::env::temp_dir().join(format!("nplay-wifi-real-{}", std::process::id()));
    fs::create_dir_all(&top).unwrap();
    let keys = Keys::open(top.join("keys.json")).unwrap();
    let clock = std::time::Instant::now();
    let first = pair(&keys, &code, None, "test").unwrap();
    println!("found and paired in {:?}", clock.elapsed());
    drop(first);
    let clock = std::time::Instant::now();
    let r = reach(&keys, false).unwrap();
    println!("connected again in {:?}", clock.elapsed());
    let (hand, own) = (r.list(HAND).unwrap().len(), r.list(MUSIC).unwrap().len());
    println!("{hand} files in its music folder, {own} in nplay's, {} MB free", r.free().unwrap() / 1_000_000);
    let (to, size) = (format!("{MUSIC}/nplay test/one"), fs::metadata(&file).unwrap().len());
    let clock = std::time::Instant::now();
    r.put(&file, &to, size, &mut |_| true).unwrap();
    println!("{} MB there in {:?}", size / 1_000_000, clock.elapsed());
    assert!(size >= LONGEST as u64 || r.read(&to).unwrap().unwrap() == fs::read(&file).unwrap());
    r.remove(&to).unwrap();
    r.tidy(&format!("{MUSIC}/nplay test"), MUSIC).unwrap();
    assert_eq!((r.list(HAND).unwrap().len(), r.list(MUSIC).unwrap().len()), (hand, own));
    let _ = fs::remove_dir_all(&top);
}

/// What Sync does, with a phone whose Sync window is open and a copy of this
/// computer's library (NPLAY_TEST_DB). It pairs the first time, with NPLAY_CODE
/// and, if it isn't found, NPLAY_ADDRESS. NPLAY_KEYS is where that is kept.
/// NPLAY_ROOT is the main music folder, NPLAY_ADD and NPLAY_REMOVE an album's folder here and on the phone.
/// The phone's own changes are only shown.
#[test]
#[ignore]
fn a_real_sync() {
    use crate::{phone, share};
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let top = std::env::temp_dir().join(format!("nplay-sync-real-{}", std::process::id()));
    fs::create_dir_all(&top).unwrap();
    let keys = Keys::open(var("NPLAY_KEYS").unwrap().into()).unwrap();
    let clock = std::time::Instant::now();
    let r = match var("NPLAY_CODE") {
        Some(c) => pair(&keys, &c, var("NPLAY_ADDRESS").as_deref(), "test").unwrap(),
        None => reach(&keys, true).unwrap(),
    };
    println!("{} in {:?}, {:?} bytes free", r.peer.name, clock.elapsed(), r.free());

    let db = rusqlite::Connection::open(var("NPLAY_TEST_DB").unwrap()).unwrap();
    let sources = crate::library_sources_from(&var("NPLAY_ROOT").unwrap(), &crate::load_suite_roots());
    let choice = || {
        let ask = crate::PhoneAsk {
            add: var("NPLAY_ADD").into_iter().collect(),
            remove: var("NPLAY_REMOVE").into_iter().collect(),
            follows: vec![],
        };
        crate::phone_choice(&db, &sources, ask).unwrap()
    };
    let p = phone::Phone::read(&r).unwrap();
    println!("{:#?}", p.look(&choice()));
    let clock = std::time::Instant::now();
    let done = phone::sync(&r, p, r.free(), &choice(), &mut |_, _| true).unwrap();
    println!("{done:?} in {:?}", clock.elapsed());
    if done.added + done.removed > 0 {
        share::ask_for_scan(&r).unwrap();
    }

    let shared = crate::suite_shared_dir().unwrap();
    let places = crate::listening::Places { replaced: top.clone(), playlists: top.clone() };
    let l = share::look(&db, &r, &shared, &top.join("phone.json"), &places, &[]).unwrap();
    println!("discography {}, to send {}, error {:?}", l.discography, l.send, l.error);
    println!("stars {:?}", l.listening.map(|o| o.stars));
    if var("NPLAY_SEND").is_some() {
        println!("sent: {}", share::send(&db, &r, &shared, &[]).unwrap());
    }
    let _ = fs::remove_dir_all(&top);
}
