// SPDX-License-Identifier: GPL-3.0-or-later
//! Traktor importer against `tests/fixtures/traktor/collection_v20.nml` (Traktor Pro 4 layout).

use std::path::PathBuf;

use opencrate_core::Library;
use opencrate_core::import::{self, ImportOptions, WarningKind, traktor};
use opencrate_core::key::Key;
use opencrate_core::model::{BeatMarker, CueKind, NodeKind};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/traktor/collection_v20.nml")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn reads_collection() {
    let lib = traktor::read(&fixture()).unwrap();
    assert_eq!(lib.app, "traktor");
    let paths: Vec<&str> = lib.tracks.iter().map(|t| t.track.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "E:/Music/House/Artist A - Track One.mp3",
            "E:/Music/Techno/Artist B - Tempo Change.flac",
            "/Volumes/Macintosh HD/Users/dj/Music/Mac Track.aiff",
        ]
    );
    assert!(
        lib.warnings
            .iter()
            .any(|w| w.kind == WarningKind::Skipped && w.detail.contains("Broken"))
    );

    let t = &lib.tracks[0].track;
    assert_eq!(
        (t.title.as_str(), t.artist.as_str()),
        ("Track One", "Artist A")
    );
    assert_eq!(t.album, "Album A & Friends");
    assert_eq!(t.track_no, Some(3));
    assert_eq!((t.genre.as_str(), t.comment.as_str()), ("House", "warm-up"));
    assert_eq!(t.bitrate, Some(320));
    assert_eq!(t.duration_sec, Some(372.5));
    assert_eq!(t.rating, 4, "RANKING 204 = 4 stars");
    assert_eq!(t.year, Some(2019));
    assert_eq!(t.date_added, 1_709_164_800);
    assert_eq!(t.bpm, Some(124.0));
    assert!(t.bpm_locked, "LOCK=1");
    assert_eq!(t.key, Some("Am".parse::<Key>().unwrap()), "VALUE 21");
    assert_eq!(
        lib.tracks[0].external_id,
        "E:/:Music/:House/:Artist A - Track One.mp3"
    );

    assert_eq!(
        lib.tracks[1].track.key,
        Some("C".parse().unwrap()),
        "VALUE 0 = C major"
    );
    assert!(!lib.tracks[1].track.bpm_locked);
    // No MUSICAL_KEY: the Open Key text "12m" (= D minor) is used.
    assert_eq!(lib.tracks[2].track.key, Some("Dm".parse().unwrap()));
}

#[test]
fn converts_cues_from_milliseconds() {
    let lib = traktor::read(&fixture()).unwrap();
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
fn reads_grid_markers() {
    let lib = traktor::read(&fixture()).unwrap();
    assert_eq!(
        lib.tracks[0].beat_markers,
        vec![BeatMarker::new(0.1, 124.0)]
    );
    assert_eq!(
        lib.tracks[1].beat_markers,
        vec![BeatMarker::new(0.0, 120.0), BeatMarker::new(15.5, 128.0)],
        "sorted by position"
    );
}

#[test]
fn reads_playlist_tree() {
    let lib = traktor::read(&fixture()).unwrap();
    let top: Vec<(&str, NodeKind)> = lib
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.kind))
        .collect();
    assert_eq!(
        top,
        [
            ("_RECORDINGS", NodeKind::Playlist),
            ("Gigs", NodeKind::Folder),
            ("Mac Stuff", NodeKind::Playlist),
        ],
        "$ROOT unwrapped"
    );
    let gigs = &lib.nodes[1];
    assert_eq!(gigs.children.len(), 1, "smartlist skipped");
    assert_eq!(gigs.children[0].name, "Friday Set");
    assert_eq!(gigs.children[0].tracks, [1, 0, 1]);
    assert_eq!(lib.nodes[2].tracks, [2]);
    assert!(
        lib.warnings
            .iter()
            .any(|w| w.detail.contains("Missing.mp3"))
    );
    assert!(
        lib.warnings
            .iter()
            .any(|w| w.detail.contains("Recently Added"))
    );
}

#[test]
fn applies_into_library() {
    let imported = traktor::read(&fixture()).unwrap();
    let lib = Library::open_in_memory().unwrap();
    import::apply(&lib, &imported, &ImportOptions::default()).unwrap();
    let s = lib.stats().unwrap();
    assert_eq!((s.tracks, s.playlists, s.folders), (3, 3, 1));
    let gigs = lib
        .find_child_node(None, "Gigs", NodeKind::Folder)
        .unwrap()
        .unwrap();
    let friday = lib.child_nodes(Some(gigs.id)).unwrap();
    assert_eq!(friday[0].name, "Friday Set");
    assert_eq!(lib.node_tracks(friday[0].id).unwrap().len(), 3);
}
