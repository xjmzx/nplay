//! A phone's storage over home Wi-Fi (nref docs/device-sync-plan.md, step 8d).
//!
//! The phone waits while its Sync window is open and the computer connects, as
//! a computer's firewall turns phones away. Everything is encrypted with Noise.
//! The first time, both prove that they know the code the phone shows (XXpsk0)
//! and keep each other's key. From then on the computer is known by its key
//! (IK), and nobody else gets so much as an answer.
//!
//! A code can be guessed at only while it is used: each try at the phone costs
//! one of `TRIES`, and somebody posing as the phone has `SHAKE` to find it
//! before the computer gives up. Once paired it is worth nothing.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snow::{Builder, HandshakeState, TransportState};

use crate::store::{plain, Folder, Step, Store, HAND, MUSIC, OURS, STOPPED};

pub const PORT: u16 = 47833;
/// Said first by the computer, with how it means to go on.
const HELLO: &[u8; 7] = b"nplay1 ";
const PAIR: u8 = b'P';
const KNOWN: u8 = b'K';
const SHAKE: Duration = Duration::from_secs(10);
/// Android may take its time over a long list, or to have a big file on disk.
const WAIT: Duration = Duration::from_secs(30);
/// The phone lets go of a computer that says nothing for so long.
const IDLE: Duration = Duration::from_secs(180);
const TRIES: usize = 5;
const AT_ONCE: usize = 4;
/// What one encrypted piece can hold.
const PIECE: usize = 65535 - 16;
/// The longest thing said in one go. Music isn't said but streamed.
const LONGEST: usize = 64 << 20;

/// No letter that is taken for another.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}

fn new_code() -> Result<String, String> {
    let c: String = random::<8>()?.iter().map(|b| LETTERS[(b & 31) as usize] as char).collect();
    Ok(format!("{}-{}", &c[..4], &c[4..]))
}

/// As it is typed. `None` if it can't be one.
fn read_code(typed: &str) -> Option<String> {
    let c: String = typed
        .to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect();
    (c.len() == 8 && c.bytes().all(|b| LETTERS.contains(&b))).then_some(c)
}

/// Made slow, so that guessing is.
fn secret(code: &str) -> [u8; 32] {
    let mut h: [u8; 32] = Sha256::digest(format!("nplay pairing {code}")).into();
    for _ in 0..200_000 {
        h = Sha256::new().chain_update(h).chain_update(code).finalize().into();
    }
    h
}

// --- Who knows whom ----------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Peer {
    /// Its public key.
    pub key: String,
    pub name: String,
    /// Where it was last found.
    #[serde(default)]
    pub address: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct Book {
    private: String,
    peers: Vec<Peer>,
}

/// This device's key and those it is paired with, in a file only nplay reads.
pub struct Keys {
    file: PathBuf,
    book: Mutex<Book>,
}

impl Keys {
    pub fn open(file: PathBuf) -> Result<Self, String> {
        let bad = |e: String| format!("couldn't read the paired devices: {e}");
        let book = match fs::read_to_string(&file) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| bad(e.to_string()))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let pair = Builder::new(params(KNOWN)).generate_keypair().map_err(|e| e.to_string())?;
                Book { private: B64.encode(pair.private), peers: vec![] }
            }
            Err(e) => return Err(bad(e.to_string())),
        };
        let keys = Keys { file, book: Mutex::new(book) };
        keys.change(|_| ())?;
        Ok(keys)
    }

    fn change<T>(&self, f: impl FnOnce(&mut Vec<Peer>) -> T) -> Result<T, String> {
        let mut book = self.book.lock().map_err(|e| e.to_string())?;
        let out = f(&mut book.peers);
        let save = || -> io::Result<()> {
            let new = crate::store::with_end(&self.file, ".new");
            let _ = fs::remove_file(&new);
            let mut how = fs::OpenOptions::new();
            how.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
            let mut f = how.open(&new)?;
            f.write_all(&serde_json::to_vec(&*book)?)?;
            f.sync_all()?;
            fs::rename(&new, &self.file)
        };
        save().map_err(|e| format!("couldn't save the paired devices: {e}"))?;
        Ok(out)
    }

    pub fn peers(&self) -> Vec<Peer> {
        self.book.lock().map(|b| b.peers.clone()).unwrap_or_default()
    }

    fn add(&self, p: Peer) -> Result<(), String> {
        if self.peers().contains(&p) {
            return Ok(());
        }
        self.change(|all| {
            all.retain(|x| x.key != p.key);
            all.push(p);
        })
    }

    pub fn forget(&self, key: &str) -> Result<(), String> {
        self.change(|all| all.retain(|p| p.key != key))
    }

    fn private(&self) -> Result<Vec<u8>, String> {
        let b = self.book.lock().map_err(|e| e.to_string())?;
        B64.decode(&b.private).map_err(|e| e.to_string())
    }
}

// --- The line between them ---------------------------------------------------

fn params(how: u8) -> snow::params::NoiseParams {
    let name = if how == PAIR { "Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s" } else { "Noise_IK_25519_ChaChaPoly_BLAKE2s" };
    name.parse().expect("a known pattern")
}

fn broken<E: std::fmt::Display>(e: E) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

fn put_piece(s: &mut TcpStream, bytes: &[u8]) -> io::Result<()> {
    let mut out = Vec::with_capacity(bytes.len() + 2);
    out.extend((bytes.len() as u16).to_be_bytes());
    out.extend(bytes);
    s.write_all(&out)
}

fn get_piece(s: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut n = [0; 2];
    s.read_exact(&mut n)?;
    let mut b = vec![0; u16::from_be_bytes(n) as usize];
    s.read_exact(&mut b)?;
    Ok(b)
}

fn say(s: &mut TcpStream, h: &mut HandshakeState, what: &[u8]) -> io::Result<()> {
    let mut out = vec![0; 1024 + what.len()];
    let n = h.write_message(what, &mut out).map_err(broken)?;
    put_piece(s, &out[..n])
}

fn hear(s: &mut TcpStream, h: &mut HandshakeState) -> io::Result<Vec<u8>> {
    let got = get_piece(s)?;
    let mut out = vec![0; got.len()];
    let n = h.read_message(&got, &mut out).map_err(broken)?;
    out.truncate(n);
    Ok(out)
}

fn name_from(b: &[u8]) -> String {
    let n: String = String::from_utf8_lossy(b).chars().filter(|c| !c.is_control()).take(60).collect();
    if n.trim().is_empty() { "nplay".into() } else { n.trim().into() }
}

/// The other end, once it is known who that is.
struct Line {
    stream: TcpStream,
    noise: TransportState,
}

impl Line {
    fn new(stream: TcpStream, h: HandshakeState, wait: Duration) -> io::Result<(Self, String)> {
        let key = B64.encode(h.get_remote_static().ok_or_else(|| broken("no key"))?);
        stream.set_read_timeout(Some(wait))?;
        stream.set_write_timeout(Some(WAIT))?;
        Ok((Line { stream, noise: h.into_transport_mode().map_err(broken)? }, key))
    }

    fn put(&mut self, plain: &[u8]) -> io::Result<()> {
        let mut out = vec![0; plain.len() + 16];
        let n = self.noise.write_message(plain, &mut out).map_err(broken)?;
        put_piece(&mut self.stream, &out[..n])
    }

    fn get(&mut self) -> io::Result<Vec<u8>> {
        let got = get_piece(&mut self.stream)?;
        let mut out = vec![0; got.len()];
        let n = self.noise.read_message(&got, &mut out).map_err(broken)?;
        out.truncate(n);
        Ok(out)
    }

    /// Something of any length up to `LONGEST`.
    fn send(&mut self, what: &[u8]) -> io::Result<()> {
        self.put(&(what.len() as u32).to_be_bytes())?;
        what.chunks(PIECE).try_for_each(|c| self.put(c))
    }

    fn receive(&mut self) -> io::Result<Vec<u8>> {
        let n: [u8; 4] = self.get()?.try_into().map_err(|_| broken("out of step"))?;
        let n = u32::from_be_bytes(n) as usize;
        if n > LONGEST {
            return Err(broken("too long"));
        }
        let mut out = Vec::new();
        while out.len() < n {
            let more = self.get()?;
            if more.is_empty() {
                return Err(broken("out of step"));
            }
            out.extend(more);
        }
        (out.len() == n).then_some(out).ok_or_else(|| broken("out of step"))
    }
}

/// What the computer asks for: `Store`, in words.
#[derive(Serialize, Deserialize)]
enum Ask {
    Ping,
    List(String),
    Names(String),
    Size(String),
    Read(String),
    /// The bytes come next.
    Write(String),
    /// The file comes next, in pieces that each begin with `MORE`, or one `STOP`.
    Put(String, u64),
    Remove(String),
    Tidy(String, String),
    Free,
}
const MORE: u8 = 1;
const STOP: u8 = 0;

// --- On the phone ------------------------------------------------------------

/// A file as it comes in.
struct Coming<'a> {
    line: &'a mut Line,
    left: u64,
    piece: Vec<u8>,
    at: usize,
    /// The line itself failed, so there is nobody to answer.
    lost: bool,
    stopped: bool,
}

impl Read for Coming<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at == self.piece.len() {
            if self.left == 0 || self.stopped {
                return Ok(0);
            }
            self.piece = self.line.get().inspect_err(|_| self.lost = true)?;
            self.at = 1;
            let n = self.piece.len() as u64;
            match self.piece.first() {
                Some(&MORE) if n > 1 && n - 1 <= self.left => self.left -= n - 1,
                Some(&STOP) => {
                    self.stopped = true;
                    self.at = self.piece.len();
                    return Err(io::Error::other(STOPPED));
                }
                _ => {
                    self.lost = true;
                    return Err(broken("out of step"));
                }
            }
        }
        let n = buf.len().min(self.piece.len() - self.at);
        buf[..n].copy_from_slice(&self.piece[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// A computer may change nplay's own folder, and see the names of what is in
/// the phone's music folder.
fn allowed(a: &Ask) -> bool {
    let own = |p: &str| plain(p) && Path::new(p).starts_with(OURS) && p != OURS;
    match a {
        Ask::Ping | Ask::Free => true,
        Ask::List(d) => d == HAND || d == MUSIC,
        Ask::Names(d) => d == OURS,
        Ask::Size(p) | Ask::Read(p) | Ask::Write(p) | Ask::Put(p, _) | Ask::Remove(p) => own(p),
        Ask::Tidy(d, top) => own(d) && own(top),
    }
}

/// Answer one thing asked. An error ends the line.
fn answer(line: &mut Line, store: &Folder) -> io::Result<()> {
    let ask: Ask = serde_json::from_slice(&line.receive()?).map_err(broken)?;
    if !allowed(&ask) {
        return Err(broken("not allowed"));
    }
    fn json<T: Serialize>(v: Result<T, String>) -> Result<Vec<u8>, String> {
        serde_json::to_vec(&v?).map_err(|e| e.to_string())
    }
    let said = match &ask {
        Ask::Ping => Ok(vec![]),
        Ask::Free => json(Ok(store.free())),
        Ask::List(d) => json(store.list(d)),
        Ask::Names(d) => json(store.names(d)),
        Ask::Size(p) => json(store.size(p)),
        Ask::Read(p) => store.read(p).map(|b| match b {
            Some(mut b) => {
                b.insert(0, MORE);
                b
            }
            None => vec![],
        }),
        Ask::Write(p) => {
            let bytes = line.receive()?;
            json(store.write(p, &bytes))
        }
        Ask::Put(p, size) => {
            let mut from = Coming { line, left: *size, piece: vec![], at: 0, lost: false, stopped: false };
            let r = store.take(&mut from, p, *size, &mut |_| true);
            // It couldn't be kept: hear the rest out, so as to be able to say so.
            if r.is_err() && !from.lost && !from.stopped {
                let _ = io::copy(&mut from, &mut io::sink());
            }
            if from.lost {
                return Err(broken("cut off"));
            }
            json(r)
        }
        Ask::Remove(p) => json(store.remove(p)),
        Ask::Tidy(d, top) => json(store.tidy(d, top)),
    };
    let (ok, mut body) = match said {
        Ok(b) => (1, b),
        Err(e) => (0, e.into_bytes()),
    };
    body.insert(0, ok);
    line.send(&body)
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub code: String,
    pub addresses: Vec<String>,
    pub computers: Vec<Peer>,
    /// The computers connected now.
    pub connected: Vec<String>,
}

struct Desk {
    keys: Arc<Keys>,
    store: Folder,
    name: String,
    code: Mutex<(String, usize)>,
    lines: Mutex<BTreeMap<usize, (TcpStream, Option<Peer>)>>,
    over: AtomicBool,
}

/// Waits for computers until it is dropped.
pub struct Listener {
    desk: Arc<Desk>,
    /// Chosen by the system where a test asks for none.
    #[cfg_attr(not(test), allow(dead_code))]
    pub port: u16,
}

impl Listener {
    pub fn start(keys: Arc<Keys>, storage: PathBuf, name: &str, port: u16) -> Result<Self, String> {
        let sorry = |e: io::Error| format!("couldn't wait for the computer: {e}");
        let door = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).map_err(sorry)?;
        door.set_nonblocking(true).map_err(sorry)?;
        let port = door.local_addr().map_err(sorry)?.port();
        let desk = Arc::new(Desk {
            keys,
            store: Folder(storage),
            name: name.into(),
            code: Mutex::new((new_code()?, 0)),
            lines: Mutex::default(),
            over: AtomicBool::new(false),
        });
        let d = desk.clone();
        std::thread::spawn(move || {
            let (mut n, mut door) = (0, Some(door));
            while !d.over.load(Ordering::Relaxed) {
                match door.as_ref().map(|l| l.accept()) {
                    Some(Ok((s, _))) => {
                        n += 1;
                        d.clone().welcome(n, s);
                        continue;
                    }
                    // iOS takes it away from an app that slept: open another.
                    Some(Err(e)) if cfg!(target_os = "ios") && e.kind() != io::ErrorKind::WouldBlock => door = None,
                    Some(Err(_)) => {}
                    None => door = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).ok().filter(|l| l.set_nonblocking(true).is_ok()),
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        });
        Ok(Listener { desk, port })
    }

    pub fn now(&self) -> Waiting {
        let d = &self.desk;
        Waiting {
            code: d.code.lock().map(|c| c.0.clone()).unwrap_or_default(),
            addresses: nets().iter().map(|(a, _)| a.to_string()).collect(),
            computers: d.keys.peers(),
            connected: d.lines.lock().map(|l| l.values().filter_map(|(_, p)| Some(p.as_ref()?.key.clone())).collect()).unwrap_or_default(),
        }
    }

    pub fn forget(&self, key: &str) -> Result<(), String> {
        self.desk.keys.forget(key)?;
        for (s, p) in self.desk.lines.lock().map_err(|e| e.to_string())?.values() {
            if p.as_ref().is_some_and(|p| p.key == key) {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
        Ok(())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.desk.over.store(true, Ordering::Relaxed);
        if let Ok(l) = self.desk.lines.lock() {
            l.values().for_each(|(s, _)| drop(s.shutdown(Shutdown::Both)));
        }
    }
}

impl Desk {
    fn welcome(self: Arc<Self>, n: usize, s: TcpStream) {
        let Ok(mut lines) = self.lines.lock() else { return };
        let Ok(copy) = s.try_clone() else { return };
        if lines.values().filter(|l| l.1.is_none()).count() >= AT_ONCE {
            return;
        }
        lines.insert(n, (copy, None));
        drop(lines);
        std::thread::spawn(move || {
            let _ = self.serve(n, s);
            if let Ok(mut l) = self.lines.lock() {
                l.remove(&n);
            }
        });
    }

    fn serve(&self, n: usize, s: TcpStream) -> io::Result<()> {
        let (mut line, peer) = self.greet(s)?;
        {
            let mut lines = self.lines.lock().map_err(broken)?;
            // The same computer again: its old line is a dead one.
            for (s, _) in lines.values().filter(|(_, p)| p.as_ref().is_some_and(|p| p.key == peer.key)) {
                let _ = s.shutdown(Shutdown::Both);
            }
            if let Some(l) = lines.get_mut(&n) {
                l.1 = Some(peer);
            }
        }
        while !self.over.load(Ordering::Relaxed) {
            answer(&mut line, &self.store)?;
        }
        Ok(())
    }

    fn greet(&self, mut s: TcpStream) -> io::Result<(Line, Peer)> {
        s.set_nonblocking(false)?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(SHAKE))?;
        s.set_write_timeout(Some(SHAKE))?;
        let mut hello = [0; 8];
        s.read_exact(&mut hello)?;
        if hello[..7] != HELLO[..] {
            return Err(broken("not nplay"));
        }
        let private = self.keys.private().map_err(broken)?;
        let start = Builder::new(params(hello[7])).local_private_key(&private).and_then(|b| b.prologue(HELLO)).map_err(broken)?;
        match hello[7] {
            KNOWN => {
                let mut h = start.build_responder().map_err(broken)?;
                hear(&mut s, &mut h)?;
                let key = B64.encode(h.get_remote_static().unwrap_or_default());
                let peer = self.keys.peers().into_iter().find(|p| p.key == key).ok_or_else(|| broken("not paired"))?;
                say(&mut s, &mut h, &[])?;
                Ok((Line::new(s, h, IDLE)?.0, peer))
            }
            PAIR => {
                let code = self.code.lock().map_err(broken)?.0.clone();
                let psk = secret(&code.replace('-', ""));
                let mut h = start.psk(0, &psk).and_then(|b| b.build_responder()).map_err(broken)?;
                let first = get_piece(&mut s)?;
                // Spent before the answer is known, so that tries side by side count.
                {
                    let mut c = self.code.lock().map_err(broken)?;
                    if c.0 != code {
                        return Err(broken("an old code"));
                    }
                    c.1 += 1;
                    if c.1 >= TRIES {
                        *c = (new_code().map_err(broken)?, 0);
                    }
                }
                h.read_message(&first, &mut [0; 1024]).map_err(broken)?;
                say(&mut s, &mut h, self.name.as_bytes())?;
                let name = name_from(&hear(&mut s, &mut h)?);
                let (line, key) = Line::new(s, h, IDLE)?;
                let peer = Peer { key, name, address: None };
                self.keys.add(peer.clone()).map_err(broken)?;
                // Good for one computer.
                *self.code.lock().map_err(broken)? = (new_code().map_err(broken)?, 0);
                Ok((line, peer))
            }
            _ => Err(broken("not nplay")),
        }
    }
}

// --- On the computer ---------------------------------------------------------

/// A phone at the other end.
pub struct Remote {
    pub peer: Peer,
    line: Mutex<Option<Line>>,
}

const LOST: &str = "The connection to the phone was lost. Keep nplay's Sync window open there, and Sync again to finish.";

fn connect(at: SocketAddr, wait: Duration, how: u8) -> io::Result<TcpStream> {
    let mut s = TcpStream::connect_timeout(&at, wait)?;
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(SHAKE))?;
    s.set_write_timeout(Some(SHAKE))?;
    let mut hello = HELLO.to_vec();
    hello.push(how);
    s.write_all(&hello)?;
    Ok(s)
}

impl Remote {
    fn known(keys: &Keys, peer: &Peer, at: SocketAddr, wait: Duration) -> io::Result<Self> {
        let (private, key) = (keys.private().map_err(broken)?, B64.decode(&peer.key).map_err(broken)?);
        let mut s = connect(at, wait, KNOWN)?;
        let mut h = Builder::new(params(KNOWN))
            .local_private_key(&private)
            .and_then(|b| b.prologue(HELLO))
            .and_then(|b| b.remote_public_key(&key))
            .and_then(|b| b.build_initiator())
            .map_err(broken)?;
        say(&mut s, &mut h, &[])?;
        hear(&mut s, &mut h)?;
        let peer = Peer { address: Some(at.to_string()), ..peer.clone() };
        let me = Remote { line: Mutex::new(Some(Line::new(s, h, WAIT)?.0)), peer };
        keys.add(me.peer.clone()).map_err(broken)?;
        Ok(me)
    }

    fn pair(keys: &Keys, psk: &[u8; 32], name: &str, at: SocketAddr, wait: Duration) -> io::Result<Self> {
        let private = keys.private().map_err(broken)?;
        let mut s = connect(at, wait, PAIR)?;
        let mut h = Builder::new(params(PAIR))
            .local_private_key(&private)
            .and_then(|b| b.prologue(HELLO))
            .and_then(|b| b.psk(0, psk))
            .and_then(|b| b.build_initiator())
            .map_err(broken)?;
        say(&mut s, &mut h, &[])?;
        let theirs = name_from(&hear(&mut s, &mut h)?);
        say(&mut s, &mut h, name.as_bytes())?;
        let (line, key) = Line::new(s, h, WAIT)?;
        let me = Remote { line: Mutex::new(Some(line)), peer: Peer { key, name: theirs, address: Some(at.to_string()) } };
        // Kept only once the phone has kept this computer.
        me.ask(&Ask::Ping).map_err(broken)?;
        keys.add(me.peer.clone()).map_err(broken)?;
        Ok(me)
    }

    pub fn alive(&self) -> bool {
        self.ask(&Ask::Ping).is_ok()
    }

    fn talk<T>(&self, f: impl FnOnce(&mut Line) -> io::Result<T>) -> Result<T, String> {
        let mut line = self.line.lock().map_err(|e| e.to_string())?;
        let out = f(line.as_mut().ok_or(LOST)?);
        // Whatever was left unsaid would be taken for the next answer.
        out.map_err(|_| {
            *line = None;
            LOST.to_string()
        })
    }

    fn ask_with(&self, ask: &Ask, then: impl FnOnce(&mut Line) -> io::Result<()>) -> Result<Vec<u8>, String> {
        let mut said = self.talk(|l| {
            l.send(&serde_json::to_vec(ask)?)?;
            then(l)?;
            l.receive()
        })?;
        match said.first() {
            Some(1) => {
                said.remove(0);
                Ok(said)
            }
            Some(0) => Err(String::from_utf8_lossy(&said[1..]).into_owned()),
            _ => Err(LOST.into()),
        }
    }

    fn ask(&self, ask: &Ask) -> Result<Vec<u8>, String> {
        self.ask_with(ask, |_| Ok(()))
    }

    fn hear<T: serde::de::DeserializeOwned>(&self, ask: &Ask) -> Result<T, String> {
        serde_json::from_slice(&self.ask(ask)?).map_err(|e| e.to_string())
    }
}

impl Store for Remote {
    fn id(&self) -> String {
        format!("wifi {}", self.peer.key)
    }
    fn list(&self, dir: &str) -> Result<BTreeMap<String, u64>, String> {
        self.hear(&Ask::List(dir.into()))
    }
    fn names(&self, dir: &str) -> Result<Vec<(String, u64)>, String> {
        self.hear(&Ask::Names(dir.into()))
    }
    fn size(&self, path: &str) -> Result<Option<u64>, String> {
        self.hear(&Ask::Size(path.into()))
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let mut b = self.ask(&Ask::Read(path.into()))?;
        Ok((!b.is_empty()).then(|| {
            b.remove(0);
            b
        }))
    }
    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.ask_with(&Ask::Write(path.into()), |l| l.send(bytes)).map(|_| ())
    }
    fn put(&self, from: &Path, to: &str, size: u64, step: Step) -> Result<(), String> {
        let sorry = |e: io::Error| format!("couldn't read {}: {e}", from.display());
        let mut src = fs::File::open(from).map_err(sorry)?;
        let mut wrong = None;
        let said = self.ask_with(&Ask::Put(to.into(), size), |l| {
            let mut buf = vec![0; 1 << 20];
            let mut left = size;
            while left > 0 {
                let want = buf.len().min(left.min(1 << 20) as usize);
                // A file that got shorter or went away: the phone drops its part.
                match src.read(&mut buf[..want]) {
                    Ok(0) => wrong = Some(format!("{} changed while it was copied", from.display())),
                    Ok(n) => {
                        for c in buf[..n].chunks(PIECE - 1) {
                            l.put(&[&[MORE], c].concat())?;
                        }
                        left -= n as u64;
                        if !step(n as u64) {
                            wrong = Some(STOPPED.into());
                        }
                    }
                    Err(e) => wrong = Some(sorry(e)),
                }
                // Stopped on the very last stretch: it is there whole.
                if wrong.is_some() && left > 0 {
                    return l.put(&[STOP]);
                }
            }
            Ok(())
        });
        match wrong {
            Some(w) if w != STOPPED || said.as_ref().is_err_and(|e| e == STOPPED) => Err(w),
            _ => said.map(|_| ()),
        }
    }
    fn remove(&self, path: &str) -> Result<(), String> {
        self.hear(&Ask::Remove(path.into()))
    }
    fn tidy(&self, dir: &str, top: &str) -> Result<(), String> {
        self.hear(&Ask::Tidy(dir.into(), top.into()))
    }
    fn free(&self) -> Option<u64> {
        self.hear(&Ask::Free).ok().flatten()
    }
}

/// This device's addresses at home, and how many bits of each are the network's.
fn nets() -> Vec<(Ipv4Addr, u8)> {
    let mut out: Vec<(Ipv4Addr, u8)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) if a.ip.is_private() => Some((a.ip, u32::from(a.netmask).count_ones() as u8)),
            _ => None,
        })
        // A VPN's own address has no neighbours.
        .filter(|(_, bits)| *bits < 31)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The others in its network, or the nearest 254 of a big one.
fn neighbours(me: Ipv4Addr, bits: u8) -> Vec<Ipv4Addr> {
    let mask = u32::MAX << (32 - u32::from(bits.clamp(24, 30)));
    let (me, first) = (u32::from(me), u32::from(me) & mask);
    (first + 1..first | !mask).filter(|a| *a != me).map(Ipv4Addr::from).collect()
}

/// Those at home that have something waiting at `port`.
fn look_around(port: u16) -> Vec<SocketAddr> {
    let all: Vec<Ipv4Addr> = nets().into_iter().take(4).flat_map(|(a, b)| neighbours(a, b)).collect();
    let (next, found) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..64.min(all.len()) {
            s.spawn(|| {
                while let Some(a) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let at = SocketAddr::new(IpAddr::V4(*a), port);
                    if TcpStream::connect_timeout(&at, Duration::from_millis(400)).is_ok() {
                        found.lock().unwrap_or_else(|e| e.into_inner()).push(at);
                    }
                }
            });
        }
    });
    found.into_inner().unwrap_or_default()
}

/// A phone paired before: where it was last, and if `search`, anywhere at home.
pub fn reach(keys: &Keys, search: bool) -> Option<Remote> {
    let peers = keys.peers();
    for p in &peers {
        if let Some(at) = p.address.as_ref().and_then(|a| a.parse().ok()) {
            if let Ok(r) = Remote::known(keys, p, at, Duration::from_millis(700)) {
                return Some(r);
            }
        }
    }
    if !search || peers.is_empty() {
        return None;
    }
    let found = look_around(PORT);
    found.iter().find_map(|at| peers.iter().find_map(|p| Remote::known(keys, p, *at, Duration::from_secs(2)).ok()))
}

/// Pair with the phone that shows this code. `address` if it has to be told.
pub fn pair(keys: &Keys, code: &str, address: Option<&str>, name: &str) -> Result<Remote, String> {
    let code = read_code(code).ok_or("The code has 8 letters and digits.")?;
    let places = match address.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => {
            let at = a.parse().or_else(|_| a.parse().map(|ip| SocketAddr::new(ip, PORT)));
            vec![at.map_err(|_| "That isn't an address like the one the phone shows.")?]
        }
        None => look_around(PORT),
    };
    if places.is_empty() {
        let asked = if cfg!(target_os = "macos") {
            " If your Mac asks whether nplay may find devices on your network, allow it and pair again."
        } else {
            ""
        };
        return Err(format!("No phone found. Open Sync in nplay there, on the same Wi-Fi.{asked}"));
    }
    let psk = secret(&code);
    let mut why = None;
    for at in &places {
        match Remote::pair(keys, &psk, name, *at, Duration::from_secs(3)) {
            Ok(r) => return Ok(r),
            Err(e) => why = Some(e),
        }
    }
    // A phone hangs up on a wrong code. Anything else never got that far: macOS
    // may be keeping nplay off the network.
    use io::ErrorKind::{ConnectionReset, InvalidData, UnexpectedEof};
    match why.filter(|e| cfg!(target_os = "macos") && !matches!(e.kind(), ConnectionReset | InvalidData | UnexpectedEof)) {
        Some(e) => Err(format!("Couldn't talk to the phone: {e}.")),
        None => Err("The phone didn't take that code. Type the one it shows now.".into()),
    }
}

#[cfg(test)]
#[path = "wifi_tests.rs"]
mod tests;
