// SPDX-License-Identifier: GPL-3.0-or-later
//! Audio decoding with symphonia: any supported file → mono `f32` at the analysis sample rate.

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use super::resample::Resampler;
use crate::{Error, Result};

/// Decoded mono signal.
#[derive(Debug, Clone)]
pub struct Decoded {
    pub samples: Vec<f32>,
    /// Sample rate of `samples`.
    pub rate: u32,
    /// Sample rate of the file.
    pub source_rate: u32,
    pub channels: usize,
}

impl Decoded {
    pub fn duration_sec(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.rate)
    }
}

fn sym(e: SymError) -> Error {
    Error::Invalid(format!("audio decoding: {e}"))
}

type Opened = (
    Box<dyn FormatReader>,
    Box<dyn AudioDecoder>,
    u32,
    symphonia::core::codecs::audio::AudioCodecParameters,
);

/// Opens the default audio track of `path` with a decoder.
fn open(path: &Path) -> Result<Opened> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(sym)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| Error::Invalid("no audio track".into()))?;
    let track_id = track.id;
    let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
        return Err(Error::Invalid("no audio codec parameters".into()));
    };
    let decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(sym)?;
    Ok((format, decoder, track_id, params))
}

/// Result of decoding a whole file at its own sample rate, for the quality check.
#[derive(Debug, Clone, Default)]
pub struct Inspection {
    /// Mono mix at the file's sample rate.
    pub mono: Vec<f32>,
    pub rate: u32,
    pub channels: usize,
    /// Packets that could not be decoded (skipped).
    pub bad_packets: usize,
    /// Decoding stopped early because of a read error.
    pub read_error: Option<String>,
    /// Runs of at least three consecutive full-scale samples, over all channels.
    pub clipped_runs: usize,
    /// Highest absolute sample value.
    pub peak: f32,
}

/// Decodes the whole file without resampling, counting broken packets and clipping.
pub fn inspect(path: &Path) -> Result<Inspection> {
    let (mut format, mut decoder, track_id, _) = open(path)?;
    let mut out = Inspection::default();
    let mut interleaved: Vec<f32> = Vec::new();
    // Current run length of full-scale samples per channel.
    let mut runs: Vec<usize> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => {
                out.read_error = Some(e.to_string());
                break;
            }
        };
        if packet.track_id != track_id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            Err(SymError::DecodeError(_)) => {
                out.bad_packets += 1;
                continue;
            }
            Err(e) => {
                out.read_error = Some(e.to_string());
                break;
            }
        };
        let spec = buf.spec();
        let ch = spec.channels().count().max(1);
        if out.rate == 0 {
            out.rate = spec.rate();
            out.channels = ch;
        }
        if runs.len() < ch {
            runs.resize(ch, 0);
        }
        interleaved.clear();
        buf.copy_to_vec_interleaved(&mut interleaved);
        let scale = 1.0 / ch as f32;
        for frame in interleaved.chunks_exact(ch) {
            let mut sum = 0.0;
            for (c, &x) in frame.iter().enumerate() {
                let a = x.abs();
                out.peak = out.peak.max(a);
                if a >= 0.999 {
                    runs[c] += 1;
                    if runs[c] == 3 {
                        out.clipped_runs += 1;
                    }
                } else {
                    runs[c] = 0;
                }
                sum += x;
            }
            out.mono.push(sum * scale);
        }
    }
    if out.rate == 0 {
        return Err(Error::Invalid(
            out.read_error
                .unwrap_or_else(|| "no decodable audio".into()),
        ));
    }
    Ok(out)
}

/// Decodes `path`, mixes all channels to mono and resamples to `rate`.
///
/// Corrupt packets are skipped (like DJ software does); a file without any decodable audio is an
/// error.
pub fn decode_mono(path: &Path, rate: u32) -> Result<Decoded> {
    let (mut format, mut decoder, track_id, params) = open(path)?;
    let mut resampler: Option<Resampler> = None;
    let mut source_rate = params.sample_rate.unwrap_or(0);
    let mut channels = params.channels.as_ref().map_or(0, |c| c.count());
    let mut out = Vec::new();
    let mut interleaved: Vec<f32> = Vec::new();
    let mut mono: Vec<f32> = Vec::new();
    let mut decoded_any = false;
    let mut in_frames: u64 = 0;

    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(sym(e)),
        };
        if packet.track_id != track_id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            Err(SymError::DecodeError(_)) => continue,
            Err(e) => return Err(sym(e)),
        };
        let spec = buf.spec();
        let ch = spec.channels().count().max(1);
        if resampler.is_none() {
            source_rate = spec.rate();
            channels = ch;
            resampler = Some(Resampler::new(source_rate, rate));
        }
        interleaved.clear();
        buf.copy_to_vec_interleaved(&mut interleaved);
        mono.clear();
        let scale = 1.0 / ch as f32;
        mono.extend(
            interleaved
                .chunks_exact(ch)
                .map(|frame| frame.iter().sum::<f32>() * scale),
        );
        in_frames += mono.len() as u64;
        if let Some(r) = resampler.as_mut() {
            r.push(&mono, &mut out);
        }
        decoded_any = true;
    }
    if !decoded_any {
        return Err(Error::Invalid("no decodable audio".into()));
    }
    if let Some(r) = resampler.as_mut() {
        r.finish(&mut out);
    }
    if source_rate > 0 {
        out.truncate((in_frames * u64::from(rate) / u64::from(source_rate)) as usize);
    }
    // symphonia does not apply MP4 edit lists: drop the encoder priming samples ourselves, so
    // that positions match the audible start (AAC usually has 1024 or 2112 priming samples).
    if let Some(skip) = mp4_priming_seconds(path) {
        let n = ((skip * f64::from(rate)).round() as usize).min(out.len());
        out.drain(..n);
    }
    Ok(Decoded {
        samples: out,
        rate,
        source_rate,
        channels,
    })
}

/// Start offset (seconds) of the first audio track's edit list in an MP4/M4A file, i.e. the
/// encoder priming to skip. `None` for other files or without edit list.
pub fn mp4_priming_seconds(path: &Path) -> Option<f64> {
    use std::io::{Read, Seek, SeekFrom};
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "m4a" | "mp4" | "m4b" | "aac" | "alac") {
        return None;
    }
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();

    // Reads box headers in [start, end) and returns (type, payload start, payload end).
    fn boxes(f: &mut File, start: u64, end: u64) -> Vec<([u8; 4], u64, u64)> {
        let mut out = Vec::new();
        let mut pos = start;
        while pos + 8 <= end {
            if f.seek(SeekFrom::Start(pos)).is_err() {
                break;
            }
            let mut h = [0u8; 8];
            if f.read_exact(&mut h).is_err() {
                break;
            }
            let mut size = u64::from(u32::from_be_bytes([h[0], h[1], h[2], h[3]]));
            let kind = [h[4], h[5], h[6], h[7]];
            let mut header = 8;
            if size == 1 {
                let mut big = [0u8; 8];
                if f.read_exact(&mut big).is_err() {
                    break;
                }
                size = u64::from_be_bytes(big);
                header = 16;
            } else if size == 0 {
                size = end - pos;
            }
            if size < header {
                break;
            }
            out.push((kind, pos + header, (pos + size).min(end)));
            pos += size;
        }
        out
    }
    fn read_at(f: &mut File, pos: u64, n: usize) -> Option<Vec<u8>> {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut b = vec![0u8; n];
        f.read_exact(&mut b).ok()?;
        Some(b)
    }

    let (_, ms, me) = boxes(&mut f, 0, len)
        .into_iter()
        .find(|b| &b.0 == b"moov")?;
    for (kind, ts, te) in boxes(&mut f, ms, me) {
        if &kind != b"trak" {
            continue;
        }
        let children = boxes(&mut f, ts, te);
        let mdia = children.iter().find(|b| &b.0 == b"mdia")?;
        let mdia_children = boxes(&mut f, mdia.1, mdia.2);
        // Only the sound track ('soun' handler).
        let hdlr = mdia_children.iter().find(|b| &b.0 == b"hdlr")?;
        if read_at(&mut f, hdlr.1 + 8, 4)? != b"soun" {
            continue;
        }
        let mdhd = mdia_children.iter().find(|b| &b.0 == b"mdhd")?;
        let v = read_at(&mut f, mdhd.1, 1)?[0];
        let ts_off = if v == 1 { 20 } else { 12 };
        let t = read_at(&mut f, mdhd.1 + ts_off, 4)?;
        let timescale = u32::from_be_bytes([t[0], t[1], t[2], t[3]]);
        let edts = children.iter().find(|b| &b.0 == b"edts")?;
        let elst = boxes(&mut f, edts.1, edts.2)
            .into_iter()
            .find(|b| &b.0 == b"elst")?;
        let head = read_at(&mut f, elst.1, 8)?;
        let version = head[0];
        let count = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
        if count == 0 || timescale == 0 {
            return None;
        }
        // First entry: segment_duration (in movie timescale), media_time (in media timescale).
        let media_time = if version == 1 {
            let e = read_at(&mut f, elst.1 + 8 + 8, 8)?;
            i64::from_be_bytes([e[0], e[1], e[2], e[3], e[4], e[5], e[6], e[7]])
        } else {
            let e = read_at(&mut f, elst.1 + 8 + 4, 4)?;
            i64::from(i32::from_be_bytes([e[0], e[1], e[2], e[3]]))
        };
        return (media_time > 0).then(|| media_time as f64 / f64::from(timescale));
    }
    None
}

/// Audio properties read from the container/codec headers without decoding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    pub sample_rate: u32,
    pub channels: usize,
    pub duration_sec: Option<f64>,
}

/// Reads sample rate, channel count and (if known) duration of an audio file.
pub fn probe(path: &Path) -> Result<Probe> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(sym)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| Error::Invalid("no audio track".into()))?;
    let Some(CodecParameters::Audio(params)) = &track.codec_params else {
        return Err(Error::Invalid("no audio codec parameters".into()));
    };
    let sample_rate = params
        .sample_rate
        .ok_or_else(|| Error::Invalid("unknown sample rate".into()))?;
    let duration_sec = track.num_frames.map(|n| n as f64 / f64::from(sample_rate));
    Ok(Probe {
        sample_rate,
        channels: params.channels.as_ref().map_or(2, |c| c.count()),
        duration_sec,
    })
}
