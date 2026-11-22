// SPDX-License-Identifier: GPL-3.0-or-later
//! Rekordbox XML importer against `tests/fixtures/rekordbox/rekordbox.xml`.

use std::path::PathBuf;

use opencrate_core::Library;
use opencrate_core::import::{self, ImportOptions, rekordbox};
use opencrate_core::key::Key;
use opencrate_core::model::{BeatMarker, CueKind, NodeKind};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/rekordbox/rekordbox.xml")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn reads_tracks() {
    let lib = rekordbox::read(&fixture()).unwrap();
    assert_eq!(lib.app, "rekordbox");
    let paths: Vec<&str> = lib.tracks.iter().map(|t| t.track.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "E:/Music/House/Artist A - Track One.mp3",
            "E:/Music/Techno/Artist B - Tempo Change.flac",
            "/Users/dj/Music/Mac Track #ä.aiff",
        ]
    );
    let t = &lib.tracks[0].track;
    assert_eq!(lib.tracks[0].external_id, "101");
    assert_eq!(
        (t.title.as_str(), t.artist.as_str(), t.album.as_str()),
        ("Track One", "Artist A", "Album A")
    );
    assert_eq!(t.comment, "warm-up & more");
    assert_eq!((t.year, t.track_no), (Some(2019), Some(3)));
    assert_eq!(
        (t.duration_sec, t.bitrate, t.samplerate),
        (Some(372.0), Some(320), Some(44100))
    );
    assert_eq!(t.file_size, Some(14_900_000));
    assert_eq!(t.bpm, Some(124.0));
    assert_eq!(t.rating, 4);
    assert_eq!(t.color, Some(0xFF0000));
    assert_eq!(t.date_added, 1_709_164_800);
    assert_eq!(t.key, Some("Am".parse::<Key>().unwrap()));
    assert_eq!(
        lib.tracks[1].track.key,
        Some("C".parse().unwrap()),
        "Camelot 8B"
    );
    assert_eq!(lib.tracks[2].track.key, None);
}

#[test]
fn reads_position_marks() {
    let lib = rekordbox::read(&fixture()).unwrap();
    let got: Vec<(CueKind, Option<u8>, f64, f64, &str)> = lib.tracks[0]
        .cues
        .iter()
        .map(|c| (c.kind, c.slot, c.start_sec, c.length_sec, c.label.as_str()))
        .collect();
    let want = [
        (CueKind::Load, None, 0.1, 0.0, ""),
        (CueKind::FadeIn, None, 5.0, 0.0, ""),
        (CueKind::HotCue, Some(0), 30.0, 0.0, "Drop"),
        (CueKind::HotCue, Some(7), 61.123, 0.0, ""),
        (CueKind::Loop, Some(2), 90.0, 7.741935, "Loop 4"),
        (CueKind::Memory, None, 120.0, 0.0, "Memory"),
        (CueKind::FadeOut, None, 340.0, 0.0, ""),
    ];
    assert_eq!(got.len(), want.len(), "{got:#?}");
    for (g, w) in got.iter().zip(want) {
        assert_eq!((g.0, g.1, g.4), (w.0, w.1, w.4));
        assert!(close(g.2, w.2) && close(g.3, w.3), "{g:?} vs {w:?}");
    }
    assert_eq!(lib.tracks[0].cues[2].color, Some(0x32BE44));
}

#[test]
fn merges_per_bar_tempo_entries() {
    let lib = rekordbox::read(&fixture()).unwrap();
    assert_eq!(
        lib.tracks[0].beat_markers,
        vec![BeatMarker::new(0.1, 124.0)]
    );
    assert_eq!(
        lib.tracks[1].beat_markers,
        vec![
            BeatMarker::new(0.0, 120.0),
            BeatMarker {
                position_sec: 15.5,
                bpm: 128.0,
                beat_in_bar: 4
            },
        ]
    );
}

#[test]
fn reads_playlists_by_id_and_location() {
    let lib = rekordbox::read(&fixture()).unwrap();
    assert_eq!(lib.nodes.len(), 2, "ROOT unwrapped");
    assert_eq!(
        (lib.nodes[0].name.as_str(), lib.nodes[0].kind),
        ("Gigs", NodeKind::Folder)
    );
    assert_eq!(lib.nodes[0].children[0].tracks, [1, 0, 1]);
    assert_eq!(lib.nodes[1].tracks, [2]);
    assert!(lib.warnings.iter().any(|w| w.detail.contains("999")));

    let db = Library::open_in_memory().unwrap();
    let r = import::apply(&db, &lib, &ImportOptions::default()).unwrap();
    assert_eq!(r.tracks_added, 3);
    assert_eq!(db.stats().unwrap().hot_cues, 4);
}
