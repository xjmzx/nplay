//! A rodio `Source` that decodes a file through symphonia directly.
//!
//! rodio 0.19's own `Decoder` hands symphonia a reader that claims to be
//! seekable but reports no length. symphonia's MP4 reader fails on that with
//! a seek error, which rodio turns into an `unreachable!` panic, so no `.m4a`
//! could play; and FLAC seeking without a seek table needs the length too, so
//! the scrubber silently did nothing on those files. A plain `File` reports
//! its length, so both work here. Same symphonia, same decoders as rodio's.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::Source;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// The MP4 family: rodio's decoder must never be tried on these (it panics).
pub const MP4_AUDIO_EXTS: &[&str] = &["m4a", "m4b", "alac"];

/// Consecutive undecodable packets tolerated before the stream ends (as rodio).
const MAX_DECODE_ERRORS: usize = 3;

pub struct FileDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    /// Interleaved samples of the current packet, and the read position in it.
    buf: Vec<i16>,
    pos: usize,
    channels: u16,
    rate: u32,
    total: Option<Duration>,
}

impl FileDecoder {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let opts = FormatOptions { enable_gapless: true, ..Default::default() };
        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &opts, &MetadataOptions::default())
            .map_err(|e| e.to_string())?;
        let format = probed.format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or("no audio track")?;
        let track_id = track.id;
        let params = track.codec_params.clone();
        let decoder = symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;
        let total = params
            .time_base
            .zip(params.n_frames)
            .map(|(tb, n)| time_to_duration(tb.calc_time(n)));
        let mut me = Self {
            format,
            decoder,
            track_id,
            buf: Vec::new(),
            pos: 0,
            channels: params.channels.map(|c| c.count() as u16).unwrap_or(2),
            rate: params.sample_rate.unwrap_or(44_100),
            total,
        };
        // Decode the first packet now, so channels and rate are the stream's
        // real ones before rodio asks, and a file that yields nothing fails
        // here (where playback can skip it) rather than as silence.
        if !me.refill() {
            return Err("no audio decoded".into());
        }
        Ok(me)
    }

    /// Decode the next packet of our track into `buf`. False at the end of the
    /// stream, or when reading fails (a drive pulled mid-track ends it here).
    fn refill(&mut self) -> bool {
        let mut errors = 0;
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(_) => return false,
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    if decoded.frames() == 0 {
                        continue;
                    }
                    let spec = *decoded.spec();
                    let mut sb = SampleBuffer::<i16>::new(decoded.capacity() as u64, spec);
                    sb.copy_interleaved_ref(decoded);
                    self.channels = spec.channels.count() as u16;
                    self.rate = spec.rate;
                    self.buf.clear();
                    self.buf.extend_from_slice(sb.samples());
                    self.pos = 0;
                    return true;
                }
                Err(Error::DecodeError(_)) => {
                    errors += 1;
                    if errors > MAX_DECODE_ERRORS {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
    }
}

fn time_to_duration(t: Time) -> Duration {
    Duration::from_secs(t.seconds) + Duration::from_secs_f64(t.frac)
}

impl Iterator for FileDecoder {
    type Item = i16;

    fn next(&mut self) -> Option<i16> {
        if self.pos >= self.buf.len() && !self.refill() {
            return None;
        }
        let s = self.buf[self.pos];
        self.pos += 1;
        Some(s)
    }
}

impl Source for FileDecoder {
    // The packet's whole length, as rodio's own symphonia decoder reports it.
    // Never Some(0) mid-stream: rodio reads that as an empty source.
    fn current_frame_len(&self) -> Option<usize> {
        Some(self.buf.len())
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_rate(&self) -> u32 {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let time = Time::new(pos.as_secs(), pos.subsec_nanos() as f64 / 1e9);
        let seeked = self
            .format
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })
            .map_err(|e| SeekError::Other(Box::new(std::io::Error::other(e.to_string()))))?;
        self.decoder.reset();
        self.buf.clear();
        self.pos = 0;
        // The reader lands on a packet at or before the target; drop the
        // frames between there and the requested time.
        let mut skip = seeked.required_ts.saturating_sub(seeked.actual_ts) as usize
            * self.channels.max(1) as usize;
        while skip > 0 && self.refill() {
            let n = skip.min(self.buf.len());
            self.pos = n;
            skip -= n;
        }
        Ok(())
    }
}
