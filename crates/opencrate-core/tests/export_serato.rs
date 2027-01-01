// SPDX-License-Identifier: GPL-3.0-or-later
//! Serato export: tags in the copied files (read back with lofty and decoded following the
//! serato-tags documentation), `_Serato_/database V2` and crates.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::AudioFile;
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, FrameFlags, GeneralEncapsulatedObject};
use lofty::mp4::{AtomData, AtomIdent, Mp4File};
use lofty::mpeg::MpegFile;
use opencrate_core::Library;
use opencrate_core::analysis::{self, AnalysisOptions, CpuBackend, StoreOptions};
use opencrate_core::export::{self, CopyLayout, ExportFormat, ExportOptions};
use opencrate_core::import::WarningKind;
use opencrate_core::model::{Cue, NodeKind, Track};

fn audio(ext: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/audio")
        .join(format!("loop_124_am.{ext}"))
        .canonicalize()
        .unwrap()
}

const EXTS: [&str; 4] = ["mp3", "m4a", "flac", "ogg"];

/// Four analysed tracks with the same cues, in a folder playlist and a crate.
fn library(dir: &Path) -> Library {
    let lib = Library::open(dir.join("lib.sqlite")).unwrap();
    let mut ids = Vec::new();
    for ext in EXTS {
        let mut t = Track::new(audio(ext).to_string_lossy());
        t.title = format!("Loop {ext}");
        t.artist = "Artist A".into();
        t.color = Some(0x993333);
        ids.push(lib.insert_track(&t).unwrap());
    }
    analysis::analyze_tracks(
        &lib,
        &ids,
        &AnalysisOptions::default(),
        &StoreOptions::default(),
        &CpuBackend,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    for &id in &ids {
        lib.set_cues(
            id,
            &[
                Cue::hot_cue(0, 0.5).with_label("Drop").with_color(0x1FAD26),
                Cue::looped(Some(3), 4.0, 1.935),
                Cue::memory(8.25).with_label("Break"),
            ],
        )
        .unwrap();
    }
    let gigs = lib.create_node(None, "Gigs", NodeKind::Folder).unwrap();
    let fri = lib
        .create_node(Some(gigs), "Friday", NodeKind::Playlist)
        .unwrap();
    lib.set_node_tracks(fri, &ids).unwrap();
    let peak = lib.create_node(None, "Peak", NodeKind::Crate).unwrap();
    lib.set_node_tracks(peak, &ids[..1]).unwrap();
    lib
}

// --- independent decoding (serato-tags documentation) -----------------------------------------

fn b64_decode(s: &[u8]) -> Vec<u8> {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut bits, mut n, mut out) = (0u32, 0, Vec::new());
    for &ch in s.iter().filter(|b| !b"\n=".contains(b)) {
        bits = (bits << 6) | A.iter().position(|&x| x == ch).expect("base64 char") as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

#[derive(Debug, Default)]
struct Markers {
    /// (index, ms, rgb, label)
    cues: Vec<(u8, u32, u32, String)>,
    /// (index, start, end)
    loops: Vec<(u8, u32, u32)>,
    color: u32,
    bpm_lock: bool,
}

/// `Serato Markers2` as in the ID3 GEOB frame: `01 01`, base64, zero padding.
fn parse_markers2(data: &[u8]) -> Markers {
    assert_eq!(&data[..2], &[1, 1]);
    let end = data[2..]
        .iter()
        .position(|&b| b == 0)
        .map_or(data.len(), |p| p + 2);
    let mut b64 = data[2..end].to_vec();
    if b64.iter().filter(|&&b| b != b'\n').count() % 4 == 1 {
        b64.push(b'A');
    }
    let d = b64_decode(&b64);
    assert_eq!(&d[..2], &[1, 1]);
    let mut m = Markers::default();
    let mut p = 2;
    while d[p] != 0 {
        let z = p + d[p..].iter().position(|&b| b == 0).unwrap();
        let name = std::str::from_utf8(&d[p..z]).unwrap();
        let len = u32::from_be_bytes(d[z + 1..z + 5].try_into().unwrap()) as usize;
        let e = &d[z + 5..z + 5 + len];
        match name {
            "COLOR" => m.color = u32::from_be_bytes([0, e[1], e[2], e[3]]),
            "CUE" => m.cues.push((
                e[1],
                u32::from_be_bytes(e[2..6].try_into().unwrap()),
                u32::from_be_bytes([0, e[7], e[8], e[9]]),
                String::from_utf8(e[12..len - 1].to_vec()).unwrap(),
            )),
            "LOOP" => m.loops.push((
                e[1],
                u32::from_be_bytes(e[2..6].try_into().unwrap()),
                u32::from_be_bytes(e[6..10].try_into().unwrap()),
            )),
            "BPMLOCK" => m.bpm_lock = e[0] == 1,
            other => panic!("unexpected entry {other}"),
        }
        p = z + 5 + len;
    }
    m
}

/// MP4/FLAC value: base64 of `application/octet-stream\0\0<name>\0<GEOB data>`.
fn unwrap_value(v: &str, name: &str) -> Vec<u8> {
    let d = b64_decode(v.as_bytes());
    let prefix = format!("application/octet-stream\0\0{name}\0");
    assert!(d.starts_with(prefix.as_bytes()), "{name}: {:?}", &d[..40]);
    d[prefix.len()..].to_vec()
}

/// `Serato BeatGrid`: (position s, bpm) of the terminal marker and the number of markers.
fn parse_beatgrid(d: &[u8]) -> (f32, f32, u32) {
    assert_eq!(&d[..2], &[1, 0]);
    let n = u32::from_be_bytes(d[2..6].try_into().unwrap());
    let t = 6 + 8 * (n as usize - 1);
    (
        f32::from_be_bytes(d[t..t + 4].try_into().unwrap()),
        f32::from_be_bytes(d[t + 4..t + 8].try_into().unwrap()),
        n,
    )
}

fn geobs(path: &Path) -> Vec<(String, Vec<u8>)> {
    let f = MpegFile::read_from(&mut fs::File::open(path).unwrap(), ParseOptions::new()).unwrap();
    f.id3v2()
        .unwrap()
        .into_iter()
        .filter_map(|fr| match fr {
            Frame::Binary(b) if fr.id_str() == "GEOB" => {
                let g = GeneralEncapsulatedObject::parse(
                    &b.data,
                    ParsingMode::default(),
                    FrameFlags::default(),
                )
                .unwrap();
                Some((g.descriptor.unwrap_or_default(), g.data))
            }
            _ => None,
        })
        .collect()
}

fn mp4_value(path: &Path, name: &str) -> String {
    let f = Mp4File::read_from(&mut fs::File::open(path).unwrap(), ParseOptions::new()).unwrap();
    let ident = AtomIdent::Freeform {
        mean: "com.serato.dj".into(),
        name: name.to_string().into(),
    };
    match f
        .ilst()
        .unwrap()
        .get(&ident)
        .unwrap()
        .data()
        .next()
        .unwrap()
    {
        AtomData::UTF8(s) => s.clone(),
        other => panic!("{other:?}"),
    }
}

fn flac_value(path: &Path, key: &str) -> String {
    let f = FlacFile::read_from(&mut fs::File::open(path).unwrap(), ParseOptions::new()).unwrap();
    f.vorbis_comments().unwrap().get(key).unwrap().to_string()
}

/// Fields of a `database V2` / `.crate` file: (tag, data); `o…` fields are nested.
fn fields(mut d: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    while !d.is_empty() {
        let tag = String::from_utf8(d[..4].to_vec()).unwrap();
        let len = u32::from_be_bytes(d[4..8].try_into().unwrap()) as usize;
        out.push((tag, d[8..8 + len].to_vec()));
        d = &d[8 + len..];
    }
    out
}

fn utf16(d: &[u8]) -> String {
    let u: Vec<u16> = d
        .chunks(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&u).unwrap()
}

fn paths_in(file: &Path, outer: &str, inner: &str) -> Vec<String> {
    fields(&fs::read(file).unwrap())
        .into_iter()
        .filter(|(t, _)| t == outer)
        .flat_map(|(_, d)| fields(&d))
        .filter(|(t, _)| t == inner)
        .map(|(_, d)| utf16(&d))
        .collect()
}

// --- tests ------------------------------------------------------------------------------------

fn options(drive: &Path) -> ExportOptions {
    let mut o = ExportOptions::new(ExportFormat::Serato, drive);
    o.copy_files = Some(CopyLayout::Artist);
    o
}

#[test]
fn writes_tags_into_copies_and_crates_onto_the_drive() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let drive = dir.path().join("drive");
    fs::create_dir_all(&drive).unwrap();
    let originals: Vec<Vec<u8>> = EXTS.iter().map(|e| fs::read(audio(e)).unwrap()).collect();

    let plan = export::plan(&lib, &options(&drive)).unwrap();
    assert_eq!(plan.summary.files_to_copy, 4);
    let report = export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    assert_eq!(report.files_copied, 4);
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::UnsupportedCue && w.detail.contains(".ogg")),
        "{:?}",
        report.warnings
    );
    for (e, before) in EXTS.iter().zip(&originals) {
        assert_eq!(
            &fs::read(audio(e)).unwrap(),
            before,
            "original {e} unchanged"
        );
    }

    let music = drive.join("Music/Artist A");
    // MP3: GEOB frames. Serato positions of MP3s are 26 ms later (decoder delay).
    let g = geobs(&music.join("loop_124_am.mp3"));
    let get = |n: &str| &g.iter().find(|(d, _)| d == n).unwrap().1;
    assert!(get("Serato Markers2").len() >= 470);
    let m = parse_markers2(get("Serato Markers2"));
    assert_eq!(
        m.cues,
        [
            (0, 526, 0x00CC00, "Drop".to_string()),
            (1, 8276, 0xCC8800, "Break".to_string()),
        ]
    );
    assert_eq!(m.loops, [(3, 4026, 5961)]);
    assert_eq!(
        m.color, 0xFF9999,
        "library colour #993333 is stored as picker colour"
    );
    assert!(m.bpm_lock);
    assert_eq!(get("Serato Markers_").len(), 6 + 14 * 22 + 4);
    let (pos, bpm, n) = parse_beatgrid(get("Serato BeatGrid"));
    assert_eq!(n, 1);
    assert!((bpm - 124.0).abs() < 0.05, "{bpm}");
    // First beat at 0.5 s is a downbeat in the fixture.
    let beat = 60.0 / 124.0;
    let off = (f64::from(pos) - 0.526).rem_euclid(beat);
    assert!(off.min(beat - off) < 0.02, "grid {pos}");

    // M4A: freeform atoms, unshifted.
    let m4a = music.join("loop_124_am.m4a");
    let v = unwrap_value(&mp4_value(&m4a, "markersv2"), "Serato Markers2");
    let m = parse_markers2(&v);
    assert_eq!(m.cues[0].1, 500);
    assert_eq!(m.loops, [(3, 4000, 5935)]);
    let old = unwrap_value(&mp4_value(&m4a, "markers")[..], "Serato Markers_");
    assert_eq!(&old[..6], &[2, 5, 0, 0, 0, 14]);
    assert_eq!(u32::from_be_bytes(old[6..10].try_into().unwrap()), 500);
    let (_, bpm, _) = parse_beatgrid(&unwrap_value(
        &mp4_value(&m4a, "beatgrid"),
        "Serato BeatGrid",
    ));
    assert!((bpm - 124.0).abs() < 0.05);

    // FLAC: Vorbis comments.
    let flac = music.join("loop_124_am.flac");
    let v = unwrap_value(&flac_value(&flac, "SERATO_MARKERS_V2"), "Serato Markers2");
    assert_eq!(parse_markers2(&v).cues[0].3, "Drop");
    assert!(flac_value(&flac, "SERATO_BEATGRID").len() > 20);

    // database V2 and crates, paths relative to the drive root.
    let db = drive.join("_Serato_/database V2");
    let mut tracks = paths_in(&db, "otrk", "pfil");
    tracks.sort();
    assert_eq!(
        tracks,
        EXTS.iter()
            .map(|e| format!("Music/Artist A/loop_124_am.{e}"))
            .collect::<Vec<_>>()
            .tap_sort()
    );
    assert_eq!(
        utf16(&fields(&fs::read(&db).unwrap())[0].1),
        "2.0/Serato Scratch LIVE Database"
    );
    let crates = drive.join("_Serato_/Subcrates");
    let mut names: Vec<String> = fs::read_dir(&crates)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["Gigs%%Friday.crate", "Gigs.crate", "Peak.crate"]);
    assert_eq!(
        paths_in(&crates.join("Peak.crate"), "otrk", "ptrk"),
        ["Music/Artist A/loop_124_am.mp3"]
    );
    assert_eq!(
        paths_in(&crates.join("Gigs%%Friday.crate"), "otrk", "ptrk").len(),
        4
    );
    assert!(paths_in(&crates.join("Gigs.crate"), "otrk", "ptrk").is_empty());

    // Second run: copies are up to date although the tags changed their size.
    let plan = export::plan(&lib, &options(&drive)).unwrap();
    assert_eq!(plan.summary.files_to_copy, 0, "{:?}", plan.copies);
    let report = export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    assert_eq!(report.files_copied, 0);
    let m = parse_markers2(&geobs(&music.join("loop_124_am.mp3"))[0].1);
    assert_eq!(m.cues.len(), 2, "tags replaced, not duplicated");
    assert_eq!(
        geobs(&music.join("loop_124_am.mp3"))
            .iter()
            .filter(|(d, _)| d.starts_with("Serato"))
            .count(),
        3
    );

    // A crate that disappeared from the selection is removed, Serato's own files stay.
    fs::write(crates.join("Mine.crate"), b"x").unwrap();
    let mut o = options(&drive);
    o.selection = vec![lib.child_nodes(None).unwrap().last().unwrap().id];
    let plan = export::plan(&lib, &o).unwrap();
    export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    let mut names: Vec<String> = fs::read_dir(&crates)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["Mine.crate", "Peak.crate"]);
}

trait TapSort {
    fn tap_sort(self) -> Self;
}
impl TapSort for Vec<String> {
    fn tap_sort(mut self) -> Self {
        self.sort();
        self
    }
}

#[test]
fn refuses_a_foreign_serato_library() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let drive = dir.path().join("drive");
    fs::create_dir_all(drive.join("_Serato_")).unwrap();
    fs::write(drive.join("_Serato_/database V2"), b"theirs").unwrap();
    let err = export::plan(&lib, &options(&drive)).unwrap_err();
    assert!(
        err.to_string().contains("not written by OpenCrate"),
        "{err}"
    );
    assert_eq!(
        fs::read(drive.join("_Serato_/database V2")).unwrap(),
        b"theirs"
    );
}

#[test]
fn originals_are_only_tagged_when_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let drive = dir.path().join("drive");
    fs::create_dir_all(drive.join("Tracks")).unwrap();
    let file = drive.join("Tracks/loop.mp3");
    fs::copy(audio("mp3"), &file).unwrap();
    let outside = dir.path().join("elsewhere.mp3");
    fs::copy(audio("mp3"), &outside).unwrap();

    let lib = Library::open(dir.path().join("lib.sqlite")).unwrap();
    let a = lib
        .insert_track(&Track::new(file.to_string_lossy()))
        .unwrap();
    let b = lib
        .insert_track(&Track::new(outside.to_string_lossy()))
        .unwrap();
    lib.set_cues(a, &[Cue::hot_cue(0, 1.0)]).unwrap();
    let _ = b;
    let before = fs::read(&file).unwrap();

    let mut o = ExportOptions::new(ExportFormat::Serato, &drive);
    let plan = export::plan(&lib, &o).unwrap();
    // Only the file on the drive can be referenced.
    assert_eq!(plan.set.tracks.len(), 1);
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.kind == WarningKind::UnmappablePath)
    );
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.detail.contains("only crates"))
    );
    export::execute(&plan, &mut |_| true).unwrap();
    assert_eq!(fs::read(&file).unwrap(), before, "not allowed → untouched");
    assert_eq!(
        paths_in(&drive.join("_Serato_/database V2"), "otrk", "pfil"),
        ["Tracks/loop.mp3"]
    );

    o.serato_tag_originals = true;
    let plan = export::plan(&lib, &o).unwrap();
    export::execute(&plan, &mut |_| true).unwrap();
    let m = parse_markers2(&geobs(&file)[0].1);
    assert_eq!(m.cues[0].1, 1026);
}
