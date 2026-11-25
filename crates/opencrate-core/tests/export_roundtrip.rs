// SPDX-License-Identifier: GPL-3.0-or-later
//! Export round trips: Mixxx fixture → library → export → import again must give the same cues
//! (± 1 ms), beatgrids, keys and playlists. Plus end-to-end exports with file copies.

use std::fs;
use std::path::{Path, PathBuf};

use opencrate_core::Library;
use opencrate_core::export::{
    self, CopyLayout, ExportFormat, ExportOptions, ExportPlan, PathMap, TargetOs,
};
use opencrate_core::import::{self, ImportOptions, ImportedLibrary, ImportedTrack, WarningKind};
use opencrate_core::model::{Cue, CueKind, NodeKind, Track};

const MS: f64 = 0.001;

fn mixxx_library() -> Library {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mixxx/mixxxdb.sqlite");
    let imported = import::mixxx::read(&fixture).unwrap();
    let lib = Library::open_in_memory().unwrap();
    import::apply(&lib, &imported, &ImportOptions::default()).unwrap();
    lib
}

/// Export plan for the Mixxx fixture (paths `/music/…`) mapped to `E:/Music/…` on Windows.
fn windows_plan(lib: &Library, format: ExportFormat) -> ExportPlan {
    let mut opts = ExportOptions::new(format, "/nonexistent-stick");
    opts.target_os = TargetOs::Windows;
    opts.path_maps = vec![PathMap {
        from: "/music".into(),
        to: "E:/Music".into(),
    }];
    export::plan(lib, &opts).unwrap()
}

fn traktor_text(plan: &ExportPlan) -> String {
    let mut buf = Vec::new();
    let opts = export::traktor::TraktorOptions {
        analysis_lock: true,
        volume_id: None,
        now: 1_709_294_400,
    };
    export::traktor::write(&plan.set, &opts, &mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

fn rekordbox_text(plan: &ExportPlan) -> String {
    let mut buf = Vec::new();
    export::rekordbox::write(&plan.set, &mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

fn find<'a>(lib: &'a ImportedLibrary, path: &str) -> &'a ImportedTrack {
    lib.tracks
        .iter()
        .find(|t| t.track.path == path)
        .unwrap_or_else(|| panic!("{path} not re-imported"))
}

fn sorted(cues: &[Cue]) -> Vec<Cue> {
    let mut c = cues.to_vec();
    c.sort_by(|a, b| {
        a.start_sec
            .total_cmp(&b.start_sec)
            .then(a.slot.cmp(&b.slot))
    });
    c
}

/// Cues must match within 1 ms. Fade-in/out lengths are not compared (neither Traktor nor
/// Rekordbox stores them); `pad_colours_only`: the format stores colours on pads only.
fn assert_same_cues(original: &[Cue], back: &[Cue], pad_colours_only: bool) {
    let (a, b) = (sorted(original), sorted(back));
    assert_eq!(a.len(), b.len(), "{a:#?}\n{b:#?}");
    for (x, y) in a.iter().zip(&b) {
        assert_eq!((x.kind, x.slot, &x.label), (y.kind, y.slot, &y.label));
        if pad_colours_only && x.slot.is_none() {
            assert_eq!(y.color, None);
        } else {
            assert_eq!(x.color, y.color, "{x:?}");
        }
        assert!((x.start_sec - y.start_sec).abs() <= MS, "{x:?} vs {y:?}");
        if x.kind == CueKind::Loop {
            assert!((x.length_sec - y.length_sec).abs() <= MS, "{x:?} vs {y:?}");
        }
    }
}

fn assert_round_trip(
    lib: &Library,
    plan: &ExportPlan,
    back: &ImportedLibrary,
    pad_colours_only: bool,
) {
    assert_eq!(back.tracks.len(), plan.set.tracks.len());
    for et in &plan.set.tracks {
        let orig: Track = lib.track_by_path(&et.track.path).unwrap().unwrap();
        let rt = find(back, &et.target.slashed());
        assert_eq!(rt.track.title, orig.title);
        assert_eq!(rt.track.artist, orig.artist);
        assert_eq!(rt.track.key, orig.key, "{}", orig.title);
        assert_eq!(rt.track.rating, orig.rating);
        match (rt.track.bpm, orig.bpm) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 0.005),
            (a, b) => assert_eq!(a, b),
        }
        assert_same_cues(&lib.cues(orig.id).unwrap(), &rt.cues, pad_colours_only);
        let grid = lib.beat_markers(orig.id).unwrap();
        assert_eq!(grid.len(), rt.beat_markers.len(), "{}", orig.title);
        for (x, y) in grid.iter().zip(&rt.beat_markers) {
            assert!((x.position_sec - y.position_sec).abs() <= MS);
            assert!((x.bpm - y.bpm).abs() < 0.005);
        }
    }
}

fn playlist_titles(lib: &ImportedLibrary, name: &str) -> Vec<String> {
    fn walk<'a>(nodes: &'a [import::ImportedNode], name: &str) -> Option<&'a import::ImportedNode> {
        nodes.iter().find_map(|n| {
            (n.name == name)
                .then_some(n)
                .or_else(|| walk(&n.children, name))
        })
    }
    walk(&lib.nodes, name)
        .unwrap_or_else(|| panic!("no list {name}"))
        .tracks
        .iter()
        .map(|&i| lib.tracks[i].track.title.clone())
        .collect()
}

#[test]
fn traktor_round_trip_keeps_cues_grid_and_playlists() {
    let lib = mixxx_library();
    let plan = windows_plan(&lib, ExportFormat::Traktor);
    assert_eq!(plan.summary.tracks, 3);
    assert!(
        plan.warnings
            .iter()
            .all(|w| w.kind == WarningKind::MissingFile)
    );

    let nml = traktor_text(&plan);
    assert!(nml.contains(
        r#"<LOCATION DIR="/:Music/:House/:" FILE="Artist A - Track One.mp3" VOLUME="E:">"#
    ));
    assert!(nml.contains(r#"LOCK="1" LOCK_MODIFICATION_TIME="2024-03-01T12:00:00""#));
    assert!(nml.contains(r#"KEY="E:/:Music/:Techno/:Artist B - Tempo Change.flac""#));
    assert!(!nml.contains("Pad 13") || nml.contains(r#"NAME="Pad 13" DISPL_ORDER="0" TYPE="0""#));

    let back = import::traktor::parse(nml.as_bytes()).unwrap();
    assert_round_trip(&lib, &plan, &back, false);
    assert!(back.tracks[0].track.bpm_locked, "analysis lock read back");
    assert_eq!(
        playlist_titles(&back, "Friday Set"),
        ["Tempo Change", "Track One", "Tempo Change"]
    );
    assert_eq!(
        playlist_titles(&back, "Peak Time"),
        ["Track One", "Tempo Change"],
        "crate → playlist"
    );
}

#[test]
fn rekordbox_round_trip_keeps_cues_grid_and_playlists() {
    let lib = mixxx_library();
    let plan = windows_plan(&lib, ExportFormat::Rekordbox);
    let xml = rekordbox_text(&plan);
    assert!(xml.contains(
        r#"Location="file://localhost/E:/Music/House/Artist%20A%20-%20Track%20One.mp3""#
    ));
    let back = import::rekordbox::parse(xml.as_bytes()).unwrap();
    assert_round_trip(&lib, &plan, &back, true);
    assert_eq!(
        playlist_titles(&back, "Friday Set"),
        ["Tempo Change", "Track One", "Tempo Change"]
    );
    let peak = back.nodes.iter().find(|n| n.name == "Peak Time").unwrap();
    assert_eq!(peak.kind, NodeKind::Playlist);
}

#[test]
fn round_trip_through_the_library_twice_is_stable() {
    // Traktor export → import into a fresh library → export again gives the same file.
    let lib = mixxx_library();
    let first = traktor_text(&windows_plan(&lib, ExportFormat::Traktor));
    let back = import::traktor::parse(first.as_bytes()).unwrap();
    let lib2 = Library::open_in_memory().unwrap();
    import::apply(&lib2, &back, &ImportOptions::default()).unwrap();
    let mut opts = ExportOptions::new(ExportFormat::Traktor, "/nonexistent-stick");
    opts.target_os = TargetOs::Windows;
    let second = traktor_text(&export::plan(&lib2, &opts).unwrap());
    // Entry order may differ (library order), so compare the entries as sets.
    let entries = |s: &str| {
        let mut v: Vec<String> = s
            .split("<ENTRY MODIFIED")
            .skip(1)
            .map(|e| e.split("</ENTRY>").next().unwrap().to_string())
            .collect();
        v.sort();
        v
    };
    assert_eq!(entries(&first), entries(&second));
}

#[test]
fn unmappable_paths_are_reported_and_skipped() {
    let lib = mixxx_library();
    let mut opts = ExportOptions::new(ExportFormat::Traktor, "/nonexistent-stick");
    opts.target_os = TargetOs::Windows; // `/music/…` has no drive letter
    let plan = export::plan(&lib, &opts).unwrap();
    assert_eq!(plan.summary.tracks, 0);
    assert_eq!(
        plan.warnings
            .iter()
            .filter(|w| w.kind == WarningKind::UnmappablePath)
            .count(),
        3
    );
}

#[test]
fn selection_exports_only_chosen_playlists() {
    let lib = mixxx_library();
    let warm_up = lib
        .find_child_node(None, "Warm Up", NodeKind::Playlist)
        .unwrap()
        .unwrap();
    let mut opts = ExportOptions::new(ExportFormat::Traktor, "/x");
    opts.target_os = TargetOs::Windows;
    opts.path_maps = vec![PathMap {
        from: "/music".into(),
        to: "E:/Music".into(),
    }];
    opts.selection = vec![warm_up.id];
    opts.root_folder = Some("From Mixxx".into());
    let plan = export::plan(&lib, &opts).unwrap();
    assert_eq!(
        (
            plan.summary.tracks,
            plan.summary.playlists,
            plan.summary.folders
        ),
        (1, 1, 1)
    );
    assert_eq!(plan.set.nodes[0].name, "From Mixxx");
    assert_eq!(plan.set.tracks[0].track.title, "No Analysis");
}

/// A library with real (tiny) audio files in a temp folder.
fn library_with_files(dir: &Path) -> Library {
    let lib = Library::open_in_memory().unwrap();
    let src = dir.join("src");
    fs::create_dir_all(src.join("a")).unwrap();
    fs::create_dir_all(src.join("b")).unwrap();
    let files = [
        ("a/Song.mp3", "AC/DC", "Song One"),
        ("b/Song.mp3", "AC/DC", "Same Name"),
        ("b/Other.flac", "", "Other"),
    ];
    let mut ids = Vec::new();
    for (rel, artist, title) in files {
        let path = src.join(rel);
        fs::write(&path, title.as_bytes()).unwrap();
        let mut t = Track::new(path.to_string_lossy());
        t.artist = artist.into();
        t.title = title.into();
        t.duration_sec = Some(200.0);
        let id = lib.insert_track(&t).unwrap();
        lib.set_cues(id, &[Cue::hot_cue(0, 12.345)]).unwrap();
        ids.push(id);
    }
    let gigs = lib.create_node(None, "Gigs", NodeKind::Folder).unwrap();
    let set = lib
        .create_node(Some(gigs), "Friday: Set", NodeKind::Playlist)
        .unwrap();
    lib.set_node_tracks(set, &[ids[2], ids[0], ids[1]]).unwrap();
    lib
}

#[test]
fn traktor_export_with_copy_to_windows_stick() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library_with_files(dir.path());
    let stick = dir.path().join("stick");
    fs::create_dir_all(&stick).unwrap();

    let mut opts = ExportOptions::new(ExportFormat::Traktor, &stick);
    opts.target_os = TargetOs::Windows;
    opts.volume = Some("e".into());
    opts.copy_files = Some(CopyLayout::Artist);
    let plan = export::plan(&lib, &opts).unwrap();
    assert_eq!(plan.summary.files_to_copy, 3);
    let mut targets: Vec<String> = plan.set.tracks.iter().map(|t| t.target.native()).collect();
    targets.sort();
    assert_eq!(
        targets,
        [
            "E:\\Music\\AC_DC\\Song (2).mp3",
            "E:\\Music\\AC_DC\\Song.mp3",
            "E:\\Music\\Unknown Artist\\Other.flac",
        ]
    );
    assert!(plan.warnings.iter().any(|w| w.kind == WarningKind::Renamed));

    let mut calls = 0;
    let report = export::execute(&plan, &mut |_| {
        calls += 1;
        true
    })
    .unwrap();
    assert_eq!((report.files_copied, calls), (3, 3));
    let mut copied = [
        fs::read_to_string(stick.join("Music/AC_DC/Song.mp3")).unwrap(),
        fs::read_to_string(stick.join("Music/AC_DC/Song (2).mp3")).unwrap(),
    ];
    copied.sort();
    assert_eq!(copied, ["Same Name", "Song One"]);
    let nml = fs::read_to_string(stick.join("OpenCrate/traktor.nml")).unwrap();
    assert!(nml.contains(r#"DIR="/:Music/:AC_DC/:" FILE="Song (2).mp3" VOLUME="E:""#));
    let readme = fs::read_to_string(stick.join("OpenCrate/LIESMICH.txt")).unwrap();
    assert!(readme.contains("E:\\OpenCrate\\traktor.nml"), "{readme}");
    assert!(readme.contains("\r\n"), "Windows line endings");
    assert!(stick.join("OpenCrate/README.txt").is_file());

    // Second run: everything is up to date.
    let again = export::plan(&lib, &opts).unwrap();
    assert_eq!(
        (again.summary.files_to_copy, again.summary.files_up_to_date),
        (0, 3)
    );

    // Importing the written file finds the playlist and the hot cue.
    let back = import::traktor::read(&stick.join("OpenCrate/traktor.nml")).unwrap();
    assert_eq!(
        playlist_titles(&back, "Friday: Set"),
        ["Other", "Song One", "Same Name"]
    );
    assert!((back.tracks[0].cues[0].start_sec - 12.345).abs() <= MS);
}

#[test]
fn m3u_export_with_relative_paths_resolves_to_copied_files() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library_with_files(dir.path());
    let stick = dir.path().join("stick");
    fs::create_dir_all(&stick).unwrap();

    let mut opts = ExportOptions::new(ExportFormat::M3u, &stick);
    opts.target_os = TargetOs::Linux; // volume defaults to the stick's mount point
    opts.copy_files = Some(CopyLayout::Playlist);
    let plan = export::plan(&lib, &opts).unwrap();
    let report = export::execute(&plan, &mut |_| true).unwrap();
    assert_eq!(report.files_copied, 3);

    let m3u = stick.join("OpenCrate/Playlists/Gigs/Friday_ Set.m3u8");
    let text = fs::read_to_string(&m3u).unwrap();
    assert!(
        text.starts_with("#EXTM3U\n#PLAYLIST:Friday: Set\n"),
        "{text}"
    );
    assert!(
        text.contains("#EXTINF:200,Other\n../../../Music/Friday_ Set/Other.flac\n"),
        "{text}"
    );
    let back = import::m3u::read(&m3u).unwrap();
    let paths: Vec<PathBuf> = back
        .tracks
        .iter()
        .map(|t| PathBuf::from(&t.track.path))
        .collect();
    for p in &paths {
        assert!(p.is_file(), "{} must exist on the stick", p.display());
    }
    assert_eq!(back.nodes[0].name, "Friday: Set");
}

#[test]
fn copy_requires_a_volume_for_windows() {
    let lib = Library::open_in_memory().unwrap();
    let mut opts = ExportOptions::new(ExportFormat::Traktor, "/x");
    opts.target_os = TargetOs::Windows;
    opts.copy_files = Some(CopyLayout::Flat);
    assert!(export::plan(&lib, &opts).is_err());
}

#[test]
fn mp3_offset_shifts_only_mp3_files() {
    let lib = mixxx_library();
    let mut opts = ExportOptions::new(ExportFormat::Traktor, "/x");
    opts.target_os = TargetOs::Windows;
    opts.path_maps = vec![PathMap {
        from: "/music".into(),
        to: "E:/Music".into(),
    }];
    opts.mp3_offset_ms = 26.0;
    let plan = export::plan(&lib, &opts).unwrap();
    for et in &plan.set.tracks {
        let orig = lib.track_by_path(&et.track.path).unwrap().unwrap();
        let shift = if et.track.path.ends_with(".mp3") {
            0.026
        } else {
            0.0
        };
        for (a, b) in sorted(&lib.cues(orig.id).unwrap())
            .iter()
            .zip(sorted(&et.cues))
        {
            assert!((b.start_sec - a.start_sec - shift).abs() < 1e-9);
        }
        for (a, b) in lib
            .beat_markers(orig.id)
            .unwrap()
            .iter()
            .zip(&et.beat_markers)
        {
            assert!((b.position_sec - a.position_sec - shift).abs() < 1e-9);
        }
    }
}

#[test]
fn mixxx_round_trip_writes_a_readable_new_database() {
    let lib = mixxx_library();
    let out = tempfile::tempdir().unwrap();
    let mut opts = ExportOptions::new(ExportFormat::Mixxx, out.path());
    opts.target_os = TargetOs::Linux;
    opts.root_folder = Some("From OpenCrate".into());
    let plan = export::plan(&lib, &opts).unwrap();
    let report = export::execute(&plan, &mut |_| true).unwrap();
    let db = out.path().join("OpenCrate/Mixxx/mixxxdb.sqlite");
    assert_eq!(report.files_written[0], db);
    let readme = fs::read_to_string(out.path().join("OpenCrate/LIESMICH.txt")).unwrap();
    assert!(readme.contains("--settingsPath"), "{readme}");

    // Our own importer (which checks Mixxx's schema version) reads it back.
    let back = import::mixxx::read(&db).unwrap();
    assert_round_trip(&lib, &plan, &back, false);
    // Fade-in/out lengths survive in Mixxx (intro/outro ranges).
    for et in &plan.set.tracks {
        let orig = lib.track_by_path(&et.track.path).unwrap().unwrap();
        let rt = find(&back, &et.track.path);
        for (x, y) in sorted(&lib.cues(orig.id).unwrap())
            .iter()
            .zip(sorted(&rt.cues))
        {
            assert!((x.length_sec - y.length_sec).abs() <= MS, "{x:?} vs {y:?}");
        }
        assert_eq!(
            rt.track.bpm_locked,
            orig.bpm_locked || !rt.beat_markers.is_empty()
        );
    }
    // Folders are flattened, crates stay crates.
    let names: Vec<(&str, NodeKind)> = back
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.kind))
        .collect();
    assert!(
        names.contains(&("From OpenCrate / Friday Set", NodeKind::Playlist)),
        "{names:?}"
    );
    assert!(
        names.contains(&("From OpenCrate / Peak Time", NodeKind::Crate)),
        "{names:?}"
    );
    assert_eq!(
        playlist_titles(&back, "From OpenCrate / Friday Set"),
        ["Tempo Change", "Track One", "Tempo Change"]
    );

    // The schema version is the one Mixxx 2.4/2.5 writes.
    let conn = rusqlite::Connection::open(&db).unwrap();
    let v: String = conn
        .query_row(
            "SELECT value FROM settings WHERE name = 'mixxx.schema.version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v, "39");
}

#[test]
fn mixxx_export_probes_the_sample_rate_when_unknown() {
    let lib = Library::open_in_memory().unwrap();
    let flac = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/audio/loop_124_am.flac")
        .canonicalize()
        .unwrap();
    let mut t = Track::new(flac.to_string_lossy());
    t.title = "Loop".into();
    assert_eq!(t.samplerate, None);
    let id = lib.insert_track(&t).unwrap();
    lib.set_cues(
        id,
        &[Cue::hot_cue(3, 1.234), Cue::memory(5.5).with_label("M")],
    )
    .unwrap();
    lib.set_beat_markers(id, &[opencrate_core::model::BeatMarker::new(0.5, 124.0)])
        .unwrap();

    let out = tempfile::tempdir().unwrap();
    let mut opts = ExportOptions::new(ExportFormat::Mixxx, out.path());
    opts.target_os = TargetOs::Linux;
    let plan = export::plan(&lib, &opts).unwrap();
    let report = export::execute(&plan, &mut |_| true).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    let back = import::mixxx::read(&out.path().join("OpenCrate/Mixxx/mixxxdb.sqlite")).unwrap();
    let rt = &back.tracks[0];
    assert_eq!(rt.track.samplerate, Some(44_100));
    let hot = rt.cues.iter().find(|c| c.slot == Some(3)).unwrap();
    assert!((hot.start_sec - 1.234).abs() <= MS);
    let mem = rt.cues.iter().find(|c| c.kind == CueKind::Memory).unwrap();
    assert_eq!(
        (mem.label.as_str(), (mem.start_sec - 5.5).abs() <= MS),
        ("M", true)
    );
    assert!((rt.beat_markers[0].position_sec - 0.5).abs() <= MS);
    assert_eq!(rt.beat_markers[0].bpm, 124.0);
}
