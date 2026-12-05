// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing the library's metadata into the audio files – the one place where OpenCrate changes
//! the user's original files, so only on explicit request for the chosen tracks.
//!
//! Written are title, artist, album, genre, comment, year, track number, BPM and key (classic
//! notation, e.g. `Am`). Only fields that are set in the library and differ from the file are
//! written; a field that is empty in the library is left alone in the file. The tags are edited
//! through lofty's split/merge, so frames OpenCrate does not know (cover art, other programs'
//! cue data) stay as they are, and an ID3v2.3 tag stays ID3v2.3.
//!
//! Supported: MP3, AIFF, WAV (ID3v2), FLAC (Vorbis comments), M4A/MP4/AAC/ALAC (iTunes atoms).

use std::fs;
use std::path::Path;

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::AudioFile;
use lofty::flac::FlacFile;
use lofty::id3::v2::{Id3v2Tag, Id3v2Version};
use lofty::iff::aiff::AiffFile;
use lofty::iff::wav::WavFile;
use lofty::mp4::{Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::tag::{ItemKey, MergeTag, SplitTag, Tag};
use serde::Serialize;

use crate::Result;
use crate::db::Library;
use crate::import::folder::track_from_file;
use crate::key::KeyNotation;
use crate::model::{Track, TrackId};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldChange {
    /// `title`, `artist`, `album`, `genre`, `comment`, `year`, `track_no`, `bpm`, `key`
    pub field: &'static str,
    pub old: String,
    pub new: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileChanges {
    pub track_id: TrackId,
    pub path: String,
    pub changes: Vec<FieldChange>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct WriteReport {
    pub files_written: usize,
    /// Files that already matched the library.
    pub unchanged: usize,
    pub failed: Vec<(TrackId, String)>,
}

fn bpm_text(bpm: f64) -> String {
    let s = format!("{bpm:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The library's values as tag text, `None` for fields that are empty in the library.
fn wanted(t: &Track) -> Vec<(&'static str, ItemKey, Option<String>)> {
    let text = |s: &str| (!s.trim().is_empty()).then(|| s.to_string());
    vec![
        ("title", ItemKey::TrackTitle, text(&t.title)),
        ("artist", ItemKey::TrackArtist, text(&t.artist)),
        ("album", ItemKey::AlbumTitle, text(&t.album)),
        ("genre", ItemKey::Genre, text(&t.genre)),
        ("comment", ItemKey::Comment, text(&t.comment)),
        (
            "year",
            ItemKey::RecordingDate,
            t.year.map(|y| y.to_string()),
        ),
        (
            "track_no",
            ItemKey::TrackNumber,
            t.track_no.map(|n| n.to_string()),
        ),
        ("bpm", ItemKey::Bpm, t.bpm.map(bpm_text)),
        (
            "key",
            ItemKey::InitialKey,
            t.key.map(|k| k.format(KeyNotation::Classic)),
        ),
    ]
}

/// The file's current values in the same form.
fn current(file: &Track) -> Vec<Option<String>> {
    wanted(file).into_iter().map(|w| w.2).collect()
}

/// What writing would change in the file of `t`.
pub fn diff(t: &Track) -> Vec<FieldChange> {
    let file = track_from_file(Path::new(&t.path));
    let have = current(&file);
    wanted(t)
        .into_iter()
        .zip(have)
        .filter_map(|((field, _, new), old)| {
            let new = new?;
            let same = match (field, &old) {
                // Compare numbers and keys by value, not spelling ("124" vs "124.0", "8A" vs "Am").
                ("bpm", Some(o)) => {
                    t.bpm
                        .is_some_and(|b| (file.bpm.unwrap_or(-1.0) - b).abs() < 0.005)
                        || *o == new
                }
                ("key", Some(_)) => file.key == t.key,
                _ => old.as_deref() == Some(new.as_str()),
            };
            (!same).then(|| FieldChange {
                field,
                old: old.unwrap_or_default(),
                new,
            })
        })
        .collect()
}

/// Files of `ids` that writing would change, with the changes (nothing is written).
pub fn plan(lib: &Library, ids: &[TrackId]) -> Result<Vec<FileChanges>> {
    let mut out = Vec::new();
    for &id in ids {
        let Some(t) = lib.track(id)? else { continue };
        if t.missing || !Path::new(&t.path).is_file() {
            continue;
        }
        let changes = diff(&t);
        if !changes.is_empty() {
            out.push(FileChanges {
                track_id: id,
                path: t.path,
                changes,
            });
        }
    }
    Ok(out)
}

/// Tag families differ in where the BPM goes.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    /// `TBPM` (lofty: integer BPM key; the text keeps the decimals like Mixxx writes them).
    Id3,
    Vorbis,
    /// Integer `tmpo` atom plus iTunes' freeform decimal BPM.
    Mp4,
}

fn edit(tag: &mut Tag, changes: &[(ItemKey, String)], family: Family) {
    for (key, value) in changes {
        if *key == ItemKey::Bpm {
            match family {
                Family::Id3 => {
                    tag.insert_text(ItemKey::IntegerBpm, value.clone());
                }
                Family::Mp4 => {
                    let whole = value.parse::<f64>().map_or(0, |b| b.round() as u32);
                    tag.insert_text(ItemKey::IntegerBpm, whole.to_string());
                    tag.insert_text(ItemKey::Bpm, value.clone());
                }
                Family::Vorbis => {
                    tag.insert_text(ItemKey::Bpm, value.clone());
                }
            }
            continue;
        }
        tag.insert_text(*key, value.clone());
    }
}

/// Writes `changes` into one file, keeping everything else in its tag.
fn write_file(
    path: &Path,
    changes: &[(ItemKey, String)],
) -> std::result::Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let parse = ParseOptions::new().read_properties(false);
    let mut f = fs::File::open(path)?;
    let id3 = |tag: Option<Id3v2Tag>| -> (Id3v2Tag, WriteOptions) {
        let tag = tag.unwrap_or_default();
        let v23 = tag.original_version() == Id3v2Version::V3;
        let (rest, mut generic) = tag.split_tag();
        edit(&mut generic, changes, Family::Id3);
        (
            rest.merge_tag(generic),
            WriteOptions::default().use_id3v23(v23),
        )
    };
    match ext.as_str() {
        "mp3" => {
            let mut file = MpegFile::read_from(&mut f, parse)?;
            drop(f);
            let (tag, opts) = id3(file.remove_id3v2());
            file.set_id3v2(tag);
            file.save_to_path(path, opts)?;
        }
        "aif" | "aiff" => {
            let mut file = AiffFile::read_from(&mut f, parse)?;
            drop(f);
            let (tag, opts) = id3(file.remove_id3v2());
            file.set_id3v2(tag);
            file.save_to_path(path, opts)?;
        }
        "wav" | "wave" => {
            let mut file = WavFile::read_from(&mut f, parse)?;
            drop(f);
            let riff = file.remove_riff_info();
            // A new ID3v2 tag would hide the RIFF INFO values from readers that prefer ID3v2:
            // start it from them.
            let existing = file
                .remove_id3v2()
                .or_else(|| riff.clone().map(|r| Id3v2Tag::from(r.split_tag().1)));
            let (tag, opts) = id3(existing);
            file.set_id3v2(tag);
            if let Some(riff) = riff {
                let (rest, mut generic) = riff.split_tag();
                edit(&mut generic, changes, Family::Id3);
                file.set_riff_info(rest.merge_tag(generic));
            }
            file.save_to_path(path, opts)?;
        }
        "flac" => {
            let mut file = FlacFile::read_from(&mut f, parse)?;
            drop(f);
            let vc = file
                .remove_vorbis_comments()
                .unwrap_or_else(VorbisComments::default);
            let (rest, mut generic) = vc.split_tag();
            edit(&mut generic, changes, Family::Vorbis);
            file.set_vorbis_comments(rest.merge_tag(generic));
            file.save_to_path(path, WriteOptions::default())?;
        }
        "m4a" | "mp4" | "aac" | "alac" => {
            let mut file = Mp4File::read_from(&mut f, parse)?;
            drop(f);
            let ilst = file.remove_ilst().unwrap_or_else(Ilst::default);
            let (rest, mut generic) = ilst.split_tag();
            edit(&mut generic, changes, Family::Mp4);
            file.set_ilst(rest.merge_tag(generic));
            file.save_to_path(path, WriteOptions::default())?;
        }
        _ => return Err(format!("writing tags into .{ext} files is not supported").into()),
    }
    Ok(())
}

/// Writes the library's metadata into the files of `ids`. Afterwards the tracks' file size and
/// modification time are updated in the library.
pub fn write(lib: &Library, ids: &[TrackId]) -> Result<WriteReport> {
    let mut report = WriteReport::default();
    for &id in ids {
        let Some(mut t) = lib.track(id)? else {
            continue;
        };
        let path = Path::new(&t.path);
        if t.missing || !path.is_file() {
            report.failed.push((id, "file not found".into()));
            continue;
        }
        let keys: std::collections::HashMap<&str, ItemKey> =
            wanted(&t).into_iter().map(|w| (w.0, w.1)).collect();
        let changes: Vec<(ItemKey, String)> = diff(&t)
            .into_iter()
            .map(|c| (keys[c.field], c.new))
            .collect();
        if changes.is_empty() {
            report.unchanged += 1;
            continue;
        }
        match write_file(path, &changes) {
            Ok(()) => {
                report.files_written += 1;
                let fresh = track_from_file(path);
                t.file_size = fresh.file_size;
                t.file_mtime = fresh.file_mtime;
                lib.update_track(&t)?;
            }
            Err(e) => report.failed.push((id, e.to_string())),
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(name: &str) -> (tempdir::Dir, std::path::PathBuf) {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        let src = ["audio", "tagwrite"]
            .iter()
            .map(|d| fixtures.join(d).join(name))
            .find(|p| p.is_file())
            .unwrap();
        let dir = tempdir::Dir::new();
        let dst = dir.0.join(name);
        fs::copy(src, &dst).unwrap();
        (dir, dst)
    }

    mod tempdir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                use std::sync::atomic::{AtomicUsize, Ordering};
                static N: AtomicUsize = AtomicUsize::new(0);
                let p = std::env::temp_dir().join(format!(
                    "opencrate-tagwrite-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&p).unwrap();
                Self(p)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn writes_changed_fields_and_keeps_the_rest() {
        for name in [
            "loop_124_am.mp3",
            "loop_124_am.flac",
            "loop.m4a",
            "loop.wav",
        ] {
            let (_dir, path) = copy(name);
            let before = track_from_file(&path);
            let lib = Library::open_in_memory().unwrap();
            let mut t = before.clone();
            t.title = "New Title".into();
            t.genre = "Techno".into();
            t.year = Some(2024);
            t.bpm = Some(124.5);
            t.key = Some("8A".parse().unwrap());
            t.comment = String::new(); // empty in the library: left alone in the file
            let id = lib.insert_track(&t).unwrap();

            let plan = plan(&lib, &[id]).unwrap();
            let fields: Vec<&str> = plan[0].changes.iter().map(|c| c.field).collect();
            assert!(
                fields.contains(&"title") && fields.contains(&"genre"),
                "{name}: {fields:?}"
            );

            let report = write(&lib, &[id]).unwrap();
            assert_eq!(report.files_written, 1, "{name}: {report:?}");
            let after = track_from_file(&path);
            assert_eq!(after.title, "New Title");
            assert_eq!(after.genre, "Techno");
            assert_eq!(after.year, Some(2024));
            assert_eq!(after.bpm, Some(124.5));
            assert_eq!(after.key, t.key);
            assert_eq!(after.artist, before.artist, "{name}: untouched field");
            assert_eq!(after.comment, before.comment);
            assert_eq!(
                after.duration_sec.map(f64::round),
                before.duration_sec.map(f64::round)
            );
            // Nothing left to write.
            assert!(super::plan(&lib, &[id]).unwrap().is_empty(), "{name}");
            assert_eq!(write(&lib, &[id]).unwrap().unchanged, 1);
        }
    }
}
