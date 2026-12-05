// SPDX-License-Identifier: GPL-3.0-or-later
//! Rekordbox USB (CDJ) export, checked with rekordcrate's independent readers for export.pdb and
//! the ANLZ files.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use binrw::BinRead;
use opencrate_core::Library;
use opencrate_core::analysis::{self, AnalysisOptions, CpuBackend, StoreOptions};
use opencrate_core::export::{self, CopyLayout, ExportFormat, ExportOptions};
use opencrate_core::model::{Cue, NodeKind, Track};
use rekordcrate::DeviceExport;
use rekordcrate::anlz::{ANLZ, Content, CueListType};
use rekordcrate::device::PlaylistNode;
use rekordcrate::device::layout::anlz_folder;

fn audio(ext: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/audio")
        .join(format!("loop_124_am.{ext}"))
        .canonicalize()
        .unwrap()
}

/// Two analysed tracks (MP3, FLAC) with cues, in a folder playlist and a crate.
fn library(dir: &Path) -> Library {
    let lib = Library::open(dir.join("lib.sqlite")).unwrap();
    let mut ids = Vec::new();
    for (ext, artist) in [("mp3", "Artist A"), ("flac", "Artist B")] {
        let mut t = Track::new(audio(ext).to_string_lossy());
        t.title = format!("Loop {ext}");
        t.artist = artist.into();
        t.rating = 4;
        t.color = Some(0xE03C3C);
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
    lib.set_cues(
        ids[0],
        &[
            Cue::hot_cue(0, 0.5).with_label("Drop").with_color(0x32BE44),
            Cue::hot_cue(2, 2.436),
            Cue::looped(Some(3), 4.0, 1.935),
            Cue::memory(8.25).with_label("Break").with_color(0xFF0000),
        ],
    )
    .unwrap();
    let gigs = lib.create_node(None, "Gigs", NodeKind::Folder).unwrap();
    let set = lib
        .create_node(Some(gigs), "Friday", NodeKind::Playlist)
        .unwrap();
    lib.set_node_tracks(set, &[ids[1], ids[0]]).unwrap();
    let peak = lib.create_node(None, "Peak", NodeKind::Crate).unwrap();
    lib.set_node_tracks(peak, &[ids[0]]).unwrap();
    lib
}

fn read_anlz(path: &Path) -> ANLZ {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    ANLZ::read(&mut Cursor::new(bytes)).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn writes_a_device_export_readable_by_rekordcrate() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let stick = dir.path().join("stick");
    fs::create_dir_all(&stick).unwrap();

    let mut opts = ExportOptions::new(ExportFormat::RekordboxUsb, &stick);
    opts.copy_files = Some(CopyLayout::Artist);
    let plan = export::plan(&lib, &opts).unwrap();
    let report = export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    assert_eq!(report.files_copied, 2);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(stick.join("Contents/Artist A/loop_124_am.mp3").is_file());
    assert!(stick.join("OpenCrate/LIESMICH.txt").is_file());

    // export.pdb via rekordcrate's reader.
    let mut dev = DeviceExport::open(&stick).unwrap();
    let mut tracks = dev.tracks().unwrap();
    tracks.sort_by(|a, b| a.1.title.cmp(&b.1.title));
    let (mp3_id, mp3) = &tracks[1];
    assert_eq!(tracks.len(), 2);
    assert_eq!(mp3.title, "Loop mp3");
    assert_eq!(mp3.artist, "Artist A");
    assert_eq!(mp3.file_path, "/Contents/Artist A/loop_124_am.mp3");
    assert_eq!(mp3.key, "Am");
    assert!((mp3.tempo - 124.0).abs() < 0.01);
    assert_eq!(mp3.sample_rate, 44_100);
    assert_eq!(mp3.duration_secs, 12);

    let nodes = dev.playlists().unwrap();
    let names: Vec<String> = nodes.iter().map(|n| format!("{n:?}")).collect();
    let gigs = nodes
        .iter()
        .find_map(|n| match n {
            PlaylistNode::Folder(f) if f.name == "Gigs" => Some(f),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{names:#?}"));
    let friday = match &gigs.children[0] {
        PlaylistNode::Playlist(p) => p,
        other => panic!("{other:?}"),
    };
    assert_eq!(friday.name, "Friday");
    let entries = dev.playlist_tracks(friday.id).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(&entries[1], mp3_id, "order kept");

    // ANLZ files at the location the players derive from the path.
    let anlz_dir = stick
        .join("PIONEER/USBANLZ")
        .join(anlz_folder("/Contents/Artist A/loop_124_am.mp3"));
    let dat = read_anlz(&anlz_dir.join("ANLZ0000.DAT"));
    let ext = read_anlz(&anlz_dir.join("ANLZ0000.EXT"));

    let mut saw = (false, false, false, false);
    for s in &dat.sections {
        match &s.content {
            Content::Path(p) => {
                assert_eq!(p.path.to_string(), "/Contents/Artist A/loop_124_am.mp3");
                saw.0 = true;
            }
            Content::BeatGrid(g) => {
                // 12 s at 124 BPM, first beat ~17 ms (see the analysis tests).
                assert!(g.beats.len() >= 24, "{}", g.beats.len());
                assert_eq!(g.beats[0].tempo, 12400);
                assert!((15..=20).contains(&g.beats[0].time), "{}", g.beats[0].time);
                assert_eq!(g.beats[0].beat_number, 4, "the beat before the downbeat");
                assert_eq!(g.beats[1].beat_number, 1);
                saw.1 = true;
            }
            Content::CueList(l) if l.list_type == CueListType::HotCues => {
                let got: Vec<(u32, u32)> = l.cues.iter().map(|c| (c.hot_cue, c.time)).collect();
                assert_eq!(got, [(1, 500), (3, 2436), (4, 4000)]);
                assert_eq!(l.cues[2].loop_time, 5935);
                saw.2 = true;
            }
            Content::CueList(l) => {
                assert_eq!(l.cues.len(), 1);
                assert_eq!((l.cues[0].hot_cue, l.cues[0].time), (0, 8250));
                saw.3 = true;
            }
            _ => {}
        }
    }
    assert_eq!(saw, (true, true, true, true));

    let mut extended = 0;
    let mut detail_len = 0;
    for s in &ext.sections {
        match &s.content {
            Content::ExtendedCueList(l) if l.list_type == CueListType::HotCues => {
                assert_eq!(l.cues[0].comment.to_string(), "Drop");
                assert_eq!(l.cues[0].hot_cue_color_rgb, (0x32, 0xBE, 0x44));
                assert_eq!(l.cues[1].comment.to_string(), "");
                extended += 1;
            }
            Content::ExtendedCueList(l) => {
                assert_eq!(l.cues[0].comment.to_string(), "Break");
                extended += 1;
            }
            Content::WaveformDetail(w) => detail_len = w.data.len(),
            _ => {}
        }
    }
    assert_eq!(extended, 2);
    assert_eq!(detail_len, 1800, "12 s × 150 points/s");
}

#[test]
fn never_overwrites_a_foreign_rekordbox_export_but_replaces_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let stick = dir.path().join("stick");
    fs::create_dir_all(stick.join("PIONEER/rekordbox")).unwrap();
    fs::write(
        stick.join("PIONEER/rekordbox/export.pdb"),
        b"from rekordbox",
    )
    .unwrap();
    let opts = ExportOptions::new(ExportFormat::RekordboxUsb, &stick);
    let err = export::plan(&lib, &opts).unwrap_err();
    assert!(
        err.to_string().contains("not written by OpenCrate"),
        "{err}"
    );
    assert_eq!(
        fs::read(stick.join("PIONEER/rekordbox/export.pdb")).unwrap(),
        b"from rekordbox"
    );

    // A stick with OpenCrate's own earlier export is updated.
    let fresh = dir.path().join("fresh");
    fs::create_dir_all(&fresh).unwrap();
    let mut opts = ExportOptions::new(ExportFormat::RekordboxUsb, &fresh);
    opts.copy_files = Some(CopyLayout::Flat);
    for _ in 0..2 {
        let plan = export::plan(&lib, &opts).unwrap();
        export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    }
    let mut dev = DeviceExport::open(&fresh).unwrap();
    assert_eq!(dev.tracks().unwrap().len(), 2, "replaced, not duplicated");
}

/// 1×1 PNG.
const PNG: [u8; 67] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xFC, 0xCF, 0xC0, 0x50,
    0x0F, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xA9, 0x8C, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE,
];

#[test]
fn exports_covers_from_tags_and_folders() {
    use lofty::config::WriteOptions;
    use lofty::file::{AudioFile, TaggedFileExt};
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::tag::{Tag, TagType};

    let dir = tempfile::tempdir().unwrap();
    let mut png = PNG.to_vec();
    png.extend_from_slice(&[0x42, 0x60, 0x82]); // IEND CRC
    // Track A: cover embedded in the ID3 tag. Track B: cover.png next to it. Track C: none.
    let a = dir.path().join("a/embedded.mp3");
    let b = dir.path().join("b/folder.mp3");
    let c = dir.path().join("c/none.mp3");
    for p in [&a, &b, &c] {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::copy(audio("mp3"), p).unwrap();
    }
    let mut tagged = lofty::read_from_path(&a).unwrap();
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(TagType::Id3v2));
    }
    tagged.primary_tag_mut().unwrap().push_picture(
        Picture::unchecked(png.clone())
            .pic_type(PictureType::CoverFront)
            .mime_type(MimeType::Png)
            .build(),
    );
    tagged.save_to_path(&a, WriteOptions::default()).unwrap();
    fs::write(dir.path().join("b/cover.png"), &png).unwrap();

    let lib = Library::open(dir.path().join("lib.sqlite")).unwrap();
    for p in [&a, &b, &c] {
        lib.insert_track(&Track::new(p.to_string_lossy())).unwrap();
    }
    let stick = dir.path().join("stick");
    fs::create_dir_all(&stick).unwrap();
    let mut o = ExportOptions::new(ExportFormat::RekordboxUsb, &stick);
    o.copy_files = Some(CopyLayout::Flat);
    let plan = export::plan(&lib, &o).unwrap();
    let report = export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    assert!(
        !report.warnings.iter().any(|w| w.detail.contains("cover")),
        "{:?}",
        report.warnings
    );

    let mut dev = DeviceExport::open(&stick).unwrap();
    let mut arts: Vec<(String, String)> = dev
        .tracks()
        .unwrap()
        .into_iter()
        .map(|(_, t)| (t.filename, t.artwork_path))
        .collect();
    arts.sort();
    assert_eq!(arts[0].0, "embedded.mp3");
    assert_eq!(arts[1].0, "folder.mp3");
    assert_eq!(arts[2], ("none.mp3".to_string(), String::new()));
    for (_, art) in &arts[..2] {
        let thumb = stick.join(art.trim_start_matches('/'));
        assert!(thumb.is_file(), "{art}");
        assert!(
            thumb
                .with_file_name(thumb.file_stem().unwrap().to_string_lossy().to_string() + "_m.jpg")
                .is_file()
        );
        assert_eq!(&fs::read(&thumb).unwrap()[..2], &[0xFF, 0xD8], "JPEG");
    }
    // Identical images share one artwork.
    assert_eq!(arts[0].1, arts[1].1);
}

#[test]
fn gig_cues_come_back_from_the_stick() {
    use opencrate_core::gigcues;
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let stick = dir.path().join("stick");
    fs::create_dir_all(&stick).unwrap();
    let mut opts = ExportOptions::new(ExportFormat::RekordboxUsb, &stick);
    opts.copy_files = Some(CopyLayout::Artist);
    let plan = export::plan(&lib, &opts).unwrap();
    export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    let pdb = fs::read(stick.join("PIONEER/rekordbox/export.pdb")).unwrap();

    // At home only the first cue was kept; the stick still has all four.
    let mp3 = lib
        .tracks()
        .unwrap()
        .into_iter()
        .find(|t| t.title == "Loop mp3")
        .unwrap();
    lib.set_cues(mp3.id, &[Cue::hot_cue(0, 0.5)]).unwrap();

    let report = gigcues::scan(&lib, &stick).unwrap();
    assert_eq!(report.sources, ["rekordbox"]);
    assert_eq!((report.stick_tracks, report.matched), (2, 2));
    assert_eq!(report.tracks.len(), 1);
    let t = &report.tracks[0];
    assert_eq!(t.track_id, mp3.id);
    assert_eq!(t.added.len(), 3, "{:?}", t.added);
    assert!(t.added.iter().any(|c| c.label == "Break"));

    gigcues::apply(&lib, &[(t.track_id, t.cues.clone())]).unwrap();
    assert_eq!(lib.cues(mp3.id).unwrap().len(), 4);
    assert!(gigcues::scan(&lib, &stick).unwrap().tracks.is_empty());
    assert_eq!(
        fs::read(stick.join("PIONEER/rekordbox/export.pdb")).unwrap(),
        pdb
    );
}
