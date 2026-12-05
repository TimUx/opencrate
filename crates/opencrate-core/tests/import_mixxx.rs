// SPDX-License-Identifier: GPL-3.0-or-later
//! Mixxx importer against `tests/fixtures/mixxx/mixxxdb.sqlite`
//! (built from Mixxx's own schema by `tests/fixtures/mixxx/make_fixture.py`).

use std::path::PathBuf;

use opencrate_core::Library;
use opencrate_core::import::{self, ImportOptions, WarningKind, mixxx};
use opencrate_core::key::Key;
use opencrate_core::model::{CueKind, NodeKind};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mixxx/mixxxdb.sqlite")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn reads_tracks_metadata_and_keys() {
    let lib = mixxx::read(&fixture()).unwrap();
    assert_eq!(lib.app, "mixxx");
    let titles: Vec<&str> = lib.tracks.iter().map(|t| t.track.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Track One", "Tempo Change", "No Analysis"],
        "deleted track skipped"
    );

    let t1 = &lib.tracks[0].track;
    assert_eq!(t1.path, "/music/House/Artist A - Track One.mp3");
    assert_eq!(t1.artist, "Artist A");
    assert_eq!(t1.album, "Album A");
    assert_eq!(t1.genre, "House");
    assert_eq!(t1.comment, "warm-up");
    assert_eq!(t1.year, Some(2019));
    assert_eq!(t1.track_no, Some(3));
    assert_eq!(t1.duration_sec, Some(372.5));
    assert_eq!(t1.bitrate, Some(320));
    assert_eq!(t1.samplerate, Some(44100));
    assert_eq!(t1.file_size, Some(14_900_000));
    assert_eq!(t1.bpm, Some(124.0));
    assert!(t1.bpm_locked);
    assert_eq!(
        t1.key,
        Some("Am".parse::<Key>().unwrap()),
        "key_id 22 = A minor"
    );
    assert_eq!(t1.rating, 4);
    assert_eq!(t1.color, Some(0xFF0000));
    assert_eq!(t1.date_added, 1_709_209_815);
    assert!(t1.missing, "fixture paths do not exist");

    assert_eq!(
        lib.tracks[1].track.key,
        Some("C".parse().unwrap()),
        "key_id 1 = C major"
    );
    assert_eq!(lib.tracks[2].track.key, None, "key_id 0 = invalid");
    assert_eq!(lib.tracks[2].track.bpm, None);
    assert_eq!(lib.tracks[0].external_id, "1");
}

#[test]
fn converts_cues_from_stereo_samples() {
    let lib = mixxx::read(&fixture()).unwrap();
    let cues = &lib.tracks[0].cues;
    let summary: Vec<(CueKind, Option<u8>, f64, f64, &str)> = cues
        .iter()
        .map(|c| (c.kind, c.slot, c.start_sec, c.length_sec, c.label.as_str()))
        .collect();
    let expected = [
        (CueKind::Load, None, 0.1, 0.0, ""),
        (CueKind::FadeIn, None, 0.1, 15.0, ""),
        (CueKind::HotCue, Some(0), 30.0, 0.0, "Drop"),
        (CueKind::HotCue, Some(7), 61.123, 0.0, ""),
        (CueKind::Loop, Some(2), 90.0, 7.741935, "Loop 4"),
        (CueKind::Memory, None, 120.0, 0.0, "Pad 13"),
        (CueKind::FadeOut, None, 340.0, 30.0, ""),
    ];
    assert_eq!(summary.len(), expected.len(), "{summary:#?}");
    for (got, want) in summary.iter().zip(expected) {
        assert_eq!((got.0, got.1, got.4), (want.0, want.1, want.4));
        assert!(close(got.2, want.2), "start {got:?} vs {want:?}");
        assert!(close(got.3, want.3), "length {got:?} vs {want:?}");
    }
    assert_eq!(cues[2].color, Some(0x32BE44));
    assert!(
        lib.warnings
            .iter()
            .any(|w| w.kind == WarningKind::UnsupportedCue && w.detail.contains("hot cue 13"))
    );
}

#[test]
fn decodes_beatgrid_and_beatmap() {
    let lib = mixxx::read(&fixture()).unwrap();
    let grid = &lib.tracks[0].beat_markers;
    assert_eq!(grid.len(), 1);
    assert!(close(grid[0].position_sec, 0.1) && close(grid[0].bpm, 124.0));

    let map = &lib.tracks[1].beat_markers;
    assert_eq!(map.len(), 2, "{map:?}");
    assert!(close(map[0].position_sec, 0.0) && close(map[0].bpm, 120.0));
    assert!(close(map[1].position_sec, 15.5) && close(map[1].bpm, 128.0));
    assert!(lib.tracks[2].beat_markers.is_empty());
}

#[test]
fn reads_regular_playlists_and_crates_only() {
    let lib = mixxx::read(&fixture()).unwrap();
    let nodes: Vec<(&str, NodeKind, &[usize])> = lib
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.kind, n.tracks.as_slice()))
        .collect();
    assert_eq!(
        nodes,
        [
            ("Warm Up", NodeKind::Playlist, &[2][..]),
            ("Friday Set", NodeKind::Playlist, &[1, 0, 1][..]),
            ("Peak Time", NodeKind::Crate, &[0, 1][..]),
        ]
    );
    let s = lib.summary();
    assert_eq!(
        (s.tracks, s.missing_files, s.playlists, s.crates),
        (3, 3, 2, 1)
    );
    assert_eq!((s.hot_cues, s.cues, s.beatgrids), (4, 8, 2));
}

#[test]
fn applies_into_library_and_reimports_without_duplicates() {
    let imported = mixxx::read(&fixture()).unwrap();
    let lib = Library::open_in_memory().unwrap();
    let opts = ImportOptions {
        into_folder: Some("Mixxx".into()),
        replace_cues: true,
        ..Default::default()
    };
    let report = import::apply(&lib, &imported, &opts).unwrap();
    assert_eq!((report.tracks_added, report.tracks_updated), (3, 0));

    let stats = lib.stats().unwrap();
    assert_eq!((stats.tracks, stats.cues, stats.hot_cues), (3, 8, 4));
    assert_eq!((stats.playlists, stats.crates, stats.folders), (2, 1, 1));

    let folder = lib
        .find_child_node(None, "Mixxx", NodeKind::Folder)
        .unwrap()
        .unwrap();
    let friday = lib
        .find_child_node(Some(folder.id), "Friday Set", NodeKind::Playlist)
        .unwrap()
        .unwrap();
    let ids = lib.node_tracks(friday.id).unwrap();
    let titles: Vec<String> = ids
        .iter()
        .map(|&id| lib.track(id).unwrap().unwrap().title)
        .collect();
    assert_eq!(titles, ["Tempo Change", "Track One", "Tempo Change"]);

    let t1 = lib
        .track_by_path("/music/House/Artist A - Track One.mp3")
        .unwrap()
        .unwrap();
    assert_eq!(lib.cues(t1.id).unwrap().len(), 7);
    assert_eq!(lib.beat_markers(t1.id).unwrap().len(), 1);
    assert_eq!(lib.track_id_by_source("mixxx", "1").unwrap(), Some(t1.id));

    // Second import: everything is matched, nothing is duplicated.
    let report = import::apply(&lib, &imported, &opts).unwrap();
    assert_eq!((report.tracks_added, report.tracks_updated), (0, 3));
    assert_eq!(report.nodes_created, 0);
    let again = lib.stats().unwrap();
    assert_eq!(again, stats);
}

#[test]
fn never_modifies_the_source_database() {
    let before = std::fs::read(fixture()).unwrap();
    mixxx::read(&fixture()).unwrap();
    assert_eq!(std::fs::read(fixture()).unwrap(), before);
}
