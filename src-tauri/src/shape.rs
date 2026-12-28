//! What a mix sounds like over its length, small enough to draw on the progress
//! bar: how much bass, middle and treble there is about every second, and where
//! the sound changes most. The changes are hints for a person marking a
//! tracklist. A smooth blend hardly shows, so they are never marks themselves.

use crate::tools;
use rustfft::{num_complex::Complex, FftPlanner};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::{fs, io};

const RATE: usize = 11025;
const FRAME: usize = 2048;
/// Frames averaged into one step, just under a second.
const FRAMES_PER_STEP: usize = 5;
const BANDS: usize = 24;
const LOW_HZ: f32 = 40.0;
const HIGH_HZ: f32 = 5400.0;
/// Steps compared on either side of a moment, about 20 seconds.
const WINDOW: usize = 20;
/// Steps two hints are kept apart, about 30 seconds.
const APART: usize = 32;
const MAX_HINTS: usize = 200;
/// Part of the cache name: raise it when the numbers would come out different.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Debug)]
pub struct Shape {
    /// Seconds between one step and the next.
    pub step: f64,
    /// Bass, middle and treble for each step in turn, 0 to 255.
    pub bands: Vec<u8>,
    /// Where the sound changes, in seconds, the biggest change first.
    pub hints: Vec<f64>,
}

type Row = [f32; BANDS];

/// Read mono samples to the end and take the level of each band at each step.
/// Works through the stream, so a five-hour mix needs no more memory for it.
fn levels(mut pcm: impl Read) -> io::Result<Vec<Row>> {
    let fft = FftPlanner::<f32>::new().plan_fft_forward(FRAME);
    let window: Vec<f32> = (0..FRAME)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (FRAME - 1) as f32).cos())
        .collect();
    let ratio = (HIGH_HZ / LOW_HZ).ln() / BANDS as f32;
    let hz = RATE as f32 / FRAME as f32;
    let band_of: Vec<Option<usize>> = (0..FRAME / 2)
        .map(|bin| {
            let f = bin as f32 * hz;
            (LOW_HZ..HIGH_HZ).contains(&f).then(|| (((f / LOW_HZ).ln() / ratio) as usize).min(BANDS - 1))
        })
        .collect();
    let mut rows = Vec::new();
    let mut bytes = vec![0u8; FRAME * 2];
    let mut buf = vec![Complex::new(0.0f32, 0.0); FRAME];
    let mut sum = [0.0f32; BANDS];
    let mut frames = 0;
    loop {
        match pcm.read_exact(&mut bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(rows),
            Err(e) => return Err(e),
        }
        for ((c, s), w) in buf.iter_mut().zip(bytes.chunks_exact(2)).zip(&window) {
            *c = Complex::new(i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0 * w, 0.0);
        }
        fft.process(&mut buf);
        let mut power = [0.0f32; BANDS];
        for (c, band) in buf.iter().zip(&band_of) {
            if let Some(b) = band {
                power[*b] += c.norm_sqr();
            }
        }
        for (s, p) in sum.iter_mut().zip(power) {
            *s += p.sqrt() / FRAMES_PER_STEP as f32;
        }
        frames += 1;
        if frames == FRAMES_PER_STEP {
            rows.push(sum);
            sum = [0.0; BANDS];
            frames = 0;
        }
    }
}

fn shape_of(rows: &[Row]) -> Shape {
    let step = (FRAMES_PER_STEP * FRAME) as f64 / RATE as f64;
    let third = BANDS / 3;
    let mut bands = vec![0u8; rows.len() * 3];
    for b in 0..3 {
        let level = |r: &Row| r[b * third..(b + 1) * third].iter().sum::<f32>();
        let mut sorted: Vec<f32> = rows.iter().map(level).collect();
        sorted.sort_by(f32::total_cmp);
        // Against a loud moment, not the loudest, so one crash dims nothing.
        let full = sorted.get(sorted.len() * 98 / 100).copied().unwrap_or(0.0).max(1e-3);
        for (i, r) in rows.iter().enumerate() {
            bands[i * 3 + b] = (level(r) / full * 255.0).min(255.0) as u8;
        }
    }
    let hints = changes(rows).into_iter().map(|i| i as f64 * step).collect();
    Shape { step, bands, hints }
}

/// The steps where the sound before and after differ most, biggest first.
fn changes(rows: &[Row]) -> Vec<usize> {
    let n = rows.len();
    if n <= WINDOW * 2 {
        return Vec::new();
    }
    // Each band on its own scale, so a quiet one counts as much as the bass.
    let mut z: Vec<Row> = rows.iter().map(|r| r.map(|v| (v + 1e-2).ln())).collect();
    for b in 0..BANDS {
        let mean = z.iter().map(|r| r[b]).sum::<f32>() / n as f32;
        let spread = (z.iter().map(|r| (r[b] - mean).powi(2)).sum::<f32>() / n as f32).sqrt();
        for r in &mut z {
            r[b] = if spread > 1e-3 { (r[b] - mean) / spread } else { 0.0 };
        }
    }
    let average = |from: usize| -> Row {
        let mut a = [0.0; BANDS];
        for r in &z[from..from + WINDOW] {
            for (x, v) in a.iter_mut().zip(r) {
                *x += v / WINDOW as f32;
            }
        }
        a
    };
    let mut found: Vec<(usize, f32)> = (WINDOW..=n - WINDOW)
        .map(|i| {
            let (was, is) = (average(i - WINDOW), average(i));
            (i, was.iter().zip(is).map(|(a, b)| (a - b).powi(2)).sum::<f32>())
        })
        .filter(|(_, change)| *change > 1e-3)
        .collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<usize> = Vec::new();
    for (i, _) in found {
        if kept.len() == MAX_HINTS {
            break;
        }
        if kept.iter().all(|k| k.abs_diff(i) >= APART) {
            kept.push(i);
        }
    }
    kept
}

fn cache_file(track: &Path, dir: &Path) -> Result<PathBuf, String> {
    let meta = fs::metadata(track).map_err(|e| format!("{}: {e}", track.display()))?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (VERSION, track, meta.len(), meta.modified().ok()).hash(&mut h);
    Ok(dir.join(format!("{:016x}.json", h.finish())))
}

/// The shape of a track, from the cache when it is there. Working it out takes
/// seconds for a long mix, so call it off the main thread; one runs at a time.
pub fn of_track(track: &Path, cache_dir: &Path) -> Result<Shape, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let file = cache_file(track, cache_dir)?;
    if let Some(s) = fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return Ok(s);
    }
    let mut ffmpeg = tools::command("ffmpeg")?
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(track)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("ffmpeg launch failed: {e}"))?;
    let out = ffmpeg.stdout.take().ok_or("ffmpeg gave no output")?;
    let rows = levels(io::BufReader::with_capacity(1 << 16, out));
    let ok = ffmpeg.wait().map(|s| s.success()).unwrap_or(false);
    let rows = rows.map_err(|e| e.to_string())?;
    if !ok || rows.is_empty() {
        return Err(format!("could not read the sound of {}", track.display()));
    }
    let shape = shape_of(&rows);
    // Only a cache: not being able to write it costs time, nothing else.
    let tmp = file.with_extension("tmp");
    let _ = fs::create_dir_all(cache_dir);
    if let Ok(json) = serde_json::to_vec(&shape) {
        let _ = fs::write(&tmp, json).and_then(|_| fs::rename(&tmp, &file));
    }
    Ok(shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, seconds: usize) -> Vec<u8> {
        (0..RATE * seconds)
            .flat_map(|i| (((std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin() * 12000.0) as i16).to_le_bytes())
            .collect()
    }

    #[test]
    fn bass_then_treble_shows_as_that_with_the_change_between() {
        let pcm = [tone(80.0, 60), tone(3000.0, 60)].concat();
        let s = shape_of(&levels(&pcm[..]).unwrap());
        assert_eq!(s.bands.len() / 3, (120.0 / s.step) as usize);
        let at = |t: f64| &s.bands[(t / s.step) as usize * 3..][..3];
        assert!(at(20.0)[0] > 200 && at(20.0)[2] < 20, "{:?}", at(20.0));
        assert!(at(100.0)[2] > 200 && at(100.0)[0] < 20, "{:?}", at(100.0));
        assert!((s.hints[0] - 60.0).abs() < 2.0, "{:?}", s.hints);
    }

    #[test]
    fn silence_and_a_moment_of_sound_give_no_hints() {
        let quiet = shape_of(&levels(&vec![0u8; RATE * 2 * 120][..]).unwrap());
        assert!(quiet.hints.is_empty() && quiet.bands.iter().all(|b| *b == 0));
        assert!(shape_of(&levels(&tone(80.0, 5)[..]).unwrap()).hints.is_empty());
        assert!(shape_of(&[]).bands.is_empty());
    }

    /// `NPLAY_MIX=… cargo test real_mix -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_mix() {
        let mix = PathBuf::from(std::env::var("NPLAY_MIX").expect("NPLAY_MIX"));
        let dir = std::env::temp_dir().join(format!("nplay-shape-{}", std::process::id()));
        for what in ["worked out", "from cache"] {
            let t = std::time::Instant::now();
            let s = of_track(&mix, &dir).unwrap();
            println!("{what} in {:?}: {} steps, {} hints", t.elapsed(), s.bands.len() / 3, s.hints.len());
        }
        if let Ok(out) = std::env::var("NPLAY_SHAPE_OUT") {
            fs::copy(cache_file(&mix, &dir).unwrap(), out).unwrap();
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
