//! A phone's storage, however it is reached: the folder the desktop opens over
//! the cable, or nplay on the phone answering over Wi-Fi (wifi.rs). Paths are
//! inside the storage, with `/` between their parts.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// nplay's own folder there. Android lets nplay write and delete anything in it
/// without asking, and nothing but audio anywhere else.
pub const OURS: &str = "Android/media/uk.fizx.nplay";
/// The music nplay puts there.
pub const MUSIC: &str = "Android/media/uk.fizx.nplay/Music";
/// The phone's own music folder: only ever read.
pub const HAND: &str = "Music";

/// Ends the name of a file that isn't whole yet. Not an audio extension.
pub const PART: &str = ".nplay-part";
/// Ends the name of a small file's next version, until it takes its place.
pub const NEW: &str = ".new";
pub const STOPPED: &str = "stopped";

/// Told of every stretch copied. Says whether to go on.
pub type Step<'a> = &'a mut dyn FnMut(u64) -> bool;

pub trait Store: Send + Sync {
    /// Tells this phone, reached this way, from another.
    fn id(&self) -> String;
    /// Every file under `dir` by its path inside it. None for no such folder.
    fn list(&self, dir: &str) -> Result<BTreeMap<String, u64>, String>;
    /// The files right in `dir`, and when each was changed.
    fn names(&self, dir: &str) -> Result<Vec<(String, u64)>, String>;
    fn size(&self, path: &str) -> Result<Option<u64>, String>;
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String>;
    /// All of it or nothing.
    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String>;
    /// Copy a file there: all of it or nothing. `STOPPED` if `step` said so.
    fn put(&self, from: &Path, to: &str, size: u64, step: Step) -> Result<(), String>;
    /// No error if it isn't there.
    fn remove(&self, path: &str) -> Result<(), String>;
    /// Remove `dir` and the folders above it while they are empty, never `top`.
    fn tidy(&self, dir: &str, top: &str) -> Result<(), String>;
    fn free(&self) -> Option<u64>;
}

/// A path that can only lead further in.
pub fn plain(path: &str) -> bool {
    !path.is_empty() && !path.contains('\\') && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

pub fn with_end(p: &Path, end: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(end);
    s.into()
}

fn name_of(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// The storage as a folder.
pub struct Folder(pub PathBuf);

impl Folder {
    fn at(&self, path: &str) -> Result<PathBuf, String> {
        plain(path).then(|| self.0.join(path)).ok_or_else(|| format!("not a place on the phone: {path}"))
    }

    /// Take `want` bytes from `src`.
    pub fn take(&self, src: &mut dyn Read, to: &str, want: u64, step: Step) -> Result<(), String> {
        let to = self.at(to)?;
        let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let part = with_end(&to, PART);
        let fail = |e: std::io::Error| if e.to_string() == STOPPED { STOPPED.into() } else { format!("couldn't copy {name}: {e}") };
        if let Some(d) = to.parent() {
            fs::create_dir_all(d).map_err(|e| format!("couldn't make a folder on the phone: {e}"))?;
        }
        let mut run = |step: Step| -> Result<(), String> {
            let mut dst = fs::File::create(&part).map_err(fail)?;
            let mut buf = vec![0u8; 1 << 20];
            let mut got = 0;
            loop {
                let n = src.read(&mut buf).map_err(fail)?;
                if n == 0 {
                    break;
                }
                got += n as u64;
                dst.write_all(&buf[..n]).map_err(fail)?;
                if !step(n as u64) {
                    return Err(STOPPED.into());
                }
            }
            dst.sync_all().map_err(fail)?;
            drop(dst);
            if got != want || fs::metadata(&part).map(|m| m.len()).ok() != Some(want) {
                return Err(format!("{name} didn't arrive whole"));
            }
            fs::rename(&part, &to).map_err(fail)
        };
        run(step).inspect_err(|_| {
            let _ = fs::remove_file(&part);
        })
    }
}

impl Store for Folder {
    fn id(&self) -> String {
        format!("folder {}", self.0.display())
    }

    fn list(&self, dir: &str) -> Result<BTreeMap<String, u64>, String> {
        let top = self.at(dir)?;
        // On an iPhone that is what Files and the Finder show as nplay's.
        #[cfg(target_os = "ios")]
        let top = if dir == HAND { crate::ios_folder().join("Documents") } else { top };
        Ok(walkdir::WalkDir::new(&top)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| {
                let rel = e.path().strip_prefix(&top).ok()?.to_string_lossy().into_owned();
                Some((rel, e.metadata().ok()?.len()))
            })
            .collect())
    }

    fn names(&self, dir: &str) -> Result<Vec<(String, u64)>, String> {
        let Ok(found) = fs::read_dir(self.at(dir)?) else { return Ok(Vec::new()) };
        Ok(found
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok().filter(|m| m.is_file())?;
                let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                Some((e.file_name().to_string_lossy().into_owned(), at.map_or(0, |t| t.as_millis() as u64)))
            })
            .collect())
    }

    fn size(&self, path: &str) -> Result<Option<u64>, String> {
        Ok(fs::metadata(self.at(path)?).ok().filter(|m| m.is_file()).map(|m| m.len()))
    }

    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        match fs::read(self.at(path)?) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("couldn't read {} on the phone: {e}", name_of(path))),
        }
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let to = self.at(path)?;
        let new = with_end(&to, NEW);
        let save = || {
            if let Some(d) = to.parent() {
                fs::create_dir_all(d)?;
            }
            let mut f = fs::File::create(&new)?;
            f.write_all(bytes)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&new, &to)
        };
        save().map_err(|e| format!("couldn't write {} on the phone: {e}", name_of(path)))
    }

    fn put(&self, from: &Path, to: &str, size: u64, step: Step) -> Result<(), String> {
        let mut src = fs::File::open(from).map_err(|e| format!("couldn't read {}: {e}", from.display()))?;
        self.take(&mut src, to, size, step)
    }

    fn remove(&self, path: &str) -> Result<(), String> {
        match fs::remove_file(self.at(path)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("couldn't remove {} from the phone: {e}", name_of(path))),
            _ => Ok(()),
        }
    }

    fn tidy(&self, dir: &str, top: &str) -> Result<(), String> {
        let (mut dir, top) = (self.at(dir)?, self.at(top)?);
        while dir != top && dir.starts_with(&top) {
            let empty = fs::read_dir(&dir).is_ok_and(|mut r| r.next().is_none());
            if !empty || fs::remove_dir(&dir).is_err() || !dir.pop() {
                break;
            }
        }
        Ok(())
    }

    /// `df`, because the desktop's folder for a cable tells nothing else.
    #[cfg(not(any(target_os = "android", target_os = "macos", target_os = "ios")))]
    fn free(&self) -> Option<u64> {
        let out = std::process::Command::new("df").args(["-B1", "--output=avail"]).arg(&self.0).output().ok()?;
        String::from_utf8_lossy(&out.stdout).lines().nth(1)?.trim().parse().ok()
    }

    /// macOS's own `df` doesn't know those options, and iOS runs no other program.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    fn free(&self) -> Option<u64> {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(self.0.as_os_str().as_bytes()).ok()?;
        // SAFETY: a zeroed statfs is a valid one to be filled in, and `path` ends in a nul.
        unsafe {
            let mut s: libc::statfs = std::mem::zeroed();
            (libc::statfs(path.as_ptr(), &mut s) == 0).then(|| s.f_bavail * u64::from(s.f_bsize))
        }
    }

    #[cfg(target_os = "android")]
    fn free(&self) -> Option<u64> {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(self.0.as_os_str().as_bytes()).ok()?;
        // SAFETY: a zeroed statvfs is a valid one to be filled in, and `path` ends in a nul.
        unsafe {
            let mut s: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(path.as_ptr(), &mut s) == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
        }
    }
}
