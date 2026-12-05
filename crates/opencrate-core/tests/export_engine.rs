// SPDX-License-Identifier: GPL-3.0-or-later
//! Engine DJ export: the database is read back with SQLite and its performance data decoded
//! following libdjinterop's blob layouts.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use opencrate_core::Library;
use opencrate_core::analysis::{self, AnalysisOptions, CpuBackend, StoreOptions};
use opencrate_core::export::{self, CopyLayout, ExportFormat, ExportOptions};
use opencrate_core::model::{Cue, CueKind, NodeKind, Track};
use rusqlite::Connection;

fn audio(ext: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/audio")
        .join(format!("loop_124_am.{ext}"))
        .canonicalize()
        .unwrap()
}

fn library(dir: &Path) -> (Library, Vec<i64>) {
    let lib = Library::open(dir.join("lib.sqlite")).unwrap();
    let mut ids = Vec::new();
    for ext in ["mp3", "flac"] {
        let mut t = Track::new(audio(ext).to_string_lossy());
        t.title = format!("Loop {ext}");
        t.artist = "Artist A".into();
        t.rating = 3;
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
            Cue::hot_cue(0, 0.5).with_label("Drop").with_color(0x1FAD26),
            Cue::looped(Some(3), 4.0, 1.935).with_label("Roll"),
            Cue::memory(8.25),
            Cue {
                kind: CueKind::Load,
                ..Cue::memory(0.25)
            },
        ],
    )
    .unwrap();
    let gigs = lib.create_node(None, "Gigs", NodeKind::Folder).unwrap();
    let fri = lib
        .create_node(Some(gigs), "Friday", NodeKind::Playlist)
        .unwrap();
    lib.set_node_tracks(fri, &[ids[1], ids[0]]).unwrap();
    let sat = lib
        .create_node(Some(gigs), "Saturday", NodeKind::Playlist)
        .unwrap();
    lib.set_node_tracks(sat, &[ids[0]]).unwrap();
    let peak = lib
        .create_node(None, "Peak; Time", NodeKind::Crate)
        .unwrap();
    lib.set_node_tracks(peak, &[ids[0]]).unwrap();
    (lib, ids)
}

fn options(drive: &Path) -> ExportOptions {
    let mut o = ExportOptions::new(ExportFormat::EngineDj, drive);
    o.copy_files = Some(CopyLayout::Artist);
    o
}

// --- decoding (libdjinterop v2/*_blob.cpp) ----------------------------------------------------

fn unzip(b: &[u8]) -> Vec<u8> {
    let n = u32::from_be_bytes(b[..4].try_into().unwrap()) as usize;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(&b[4..])
        .read_to_end(&mut out)
        .unwrap();
    assert_eq!(out.len(), n, "length prefix");
    out
}

struct R<'a>(&'a [u8]);
impl R<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn f64be(&mut self) -> f64 {
        f64::from_be_bytes(self.take(8).try_into().unwrap())
    }
    fn f64le(&mut self) -> f64 {
        f64::from_le_bytes(self.take(8).try_into().unwrap())
    }
    fn i64be(&mut self) -> i64 {
        i64::from_be_bytes(self.take(8).try_into().unwrap())
    }
    fn i64le(&mut self) -> i64 {
        i64::from_le_bytes(self.take(8).try_into().unwrap())
    }
    fn i32le(&mut self) -> i32 {
        i32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn label(&mut self) -> String {
        let n = self.u8() as usize;
        String::from_utf8(self.take(n).to_vec()).unwrap()
    }
}

/// (label, sample offset, argb) ×8 and the main cue.
fn quick_cues(b: &[u8]) -> (Vec<(String, f64, [u8; 4])>, f64) {
    let d = unzip(b);
    let mut r = R(&d);
    let n = r.i64be();
    let cues = (0..n)
        .map(|_| {
            let l = r.label();
            let pos = r.f64be();
            (l, pos, r.take(4).try_into().unwrap())
        })
        .collect();
    let adjusted = r.f64be();
    assert_eq!(r.u8(), 1);
    assert_eq!(r.f64be(), adjusted);
    assert!(r.0.is_empty());
    (cues, adjusted)
}

/// (label, start, end, start set, end set) ×8.
fn loops(b: &[u8]) -> Vec<(String, f64, f64, u8, u8)> {
    let mut r = R(b);
    let n = r.i64le();
    let out = (0..n)
        .map(|_| {
            let l = r.label();
            let (s, e) = (r.f64le(), r.f64le());
            let (a, b) = (r.u8(), r.u8());
            r.take(4);
            (l, s, e, a, b)
        })
        .collect();
    assert!(r.0.is_empty());
    out
}

/// sample rate, samples, markers (offset, index, beats to next).
fn beat_data(b: &[u8]) -> (f64, f64, Vec<(f64, i64, i32)>) {
    let d = unzip(b);
    let mut r = R(&d);
    let rate = r.f64be();
    let samples = r.f64be();
    assert_eq!(r.u8(), 1, "beat grid set");
    let mut grids = Vec::new();
    for _ in 0..2 {
        let n = r.i64be();
        let g: Vec<_> = (0..n)
            .map(|_| {
                let o = r.f64le();
                let i = r.i64le();
                let beats = r.i32le();
                r.i32le();
                (o, i, beats)
            })
            .collect();
        grids.push(g);
    }
    assert_eq!(grids[0], grids[1], "default = adjusted");
    assert_eq!(r.0, &[0; 9]);
    (rate, samples, grids.remove(0))
}

type TrackRow = (i64, String, String, String, i64, i64, f64, i64, String, i64);
type Blobs = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>);

// --- tests ------------------------------------------------------------------------------------

#[test]
fn writes_an_engine_library() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, _) = library(dir.path());
    let drive = dir.path().join("drive");
    fs::create_dir_all(&drive).unwrap();
    let plan = export::plan(&lib, &options(&drive)).unwrap();
    let report = export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    assert_eq!(report.files_copied, 2);

    let db = Connection::open(drive.join("Engine Library/Database2/m.db")).unwrap();
    let (uuid, maj, min, pat): (String, i64, i64, i64) = db
        .query_row(
            "SELECT uuid, schemaVersionMajor, schemaVersionMinor, schemaVersionPatch FROM \
             Information",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!((maj, min, pat), (3, 0, 2));
    assert_eq!(uuid.len(), 36);

    let tracks: Vec<TrackRow> = db
        .prepare(
            "SELECT id, path, filename, fileType, length, bpm, bpmAnalyzed, rating, \
             originDatabaseUuid, originTrackId FROM Track ORDER BY id",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(tracks.len(), 2);
    let paths: Vec<&str> = tracks.iter().map(|t| t.1.as_str()).collect();
    assert!(
        paths.contains(&"../Music/Artist A/loop_124_am.mp3"),
        "{paths:?}"
    );
    let mp3 = tracks.iter().find(|t| t.3 == "mp3").unwrap();
    assert_eq!(mp3.2, "loop_124_am.mp3");
    assert_eq!(mp3.4, 12);
    assert_eq!(mp3.5, 124);
    assert!((mp3.6 - 124.0).abs() < 0.05);
    assert_eq!(mp3.7, 60);
    // The schema's trigger fills the origin.
    assert_eq!((mp3.8.as_str(), mp3.9), (uuid.as_str(), mp3.0));
    let file = drive.join(mp3.1.trim_start_matches("../"));
    assert!(
        file.is_file(),
        "path resolves from the Engine Library folder"
    );

    // Performance data of the MP3.
    let (track_data, quick, lp, beats, wave): Blobs = db
        .query_row(
            "SELECT trackData, quickCues, loops, beatData, overviewWaveFormData FROM \
             PerformanceData WHERE trackId = ?",
            [mp3.0],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap();
    let td = unzip(&track_data);
    let rate = f64::from_be_bytes(td[..8].try_into().unwrap());
    let samples = i64::from_be_bytes(td[8..16].try_into().unwrap());
    let key = i32::from_be_bytes(td[16..20].try_into().unwrap());
    assert_eq!(rate, 44_100.0);
    assert!((samples - 12 * 44_100).abs() < 2_000, "{samples}");
    assert_eq!(key, 1, "A minor");

    let (cues, main) = quick_cues(&quick);
    assert_eq!(cues.len(), 8);
    assert_eq!(cues[0].0, "Drop");
    assert_eq!(cues[0].1, 0.5 * rate);
    assert_eq!(cues[0].2, [0xFF, 0x1F, 0xAD, 0x26]);
    assert_eq!(cues[1].1, 8.25 * rate, "memory cue on the first free pad");
    assert!(cues[2..].iter().all(|c| c.1 == -1.0 && c.2 == [0; 4]));
    assert_eq!(main, 0.25 * rate, "load cue is the main cue");

    let l = loops(&lp);
    assert_eq!(l.len(), 8);
    assert_eq!(l[3].0, "Roll");
    assert_eq!((l[3].1, l[3].3, l[3].4), (4.0 * rate, 1, 1));
    assert!((l[3].2 - 5.935 * rate).abs() < 1e-6);
    assert!(l.iter().enumerate().all(|(i, x)| i == 3 || x.1 == -1.0));

    let (r2, s2, grid) = beat_data(&beats);
    assert_eq!((r2, s2), (rate, samples as f64));
    assert_eq!(grid.len(), 2);
    assert_eq!(grid[0].1, -4);
    assert!(grid[0].0 < 0.0 && grid[1].0 > samples as f64);
    assert_eq!(grid[0].2 as i64, grid[1].1 - grid[0].1);
    let spb = (grid[1].0 - grid[0].0) / (grid[1].1 - grid[0].1) as f64;
    assert!((60.0 * rate / spb - 124.0).abs() < 0.05);
    // Index 0 (a downbeat) lies on the fixture's first beat at 0.5 s.
    let zero = grid[0].0 + 4.0 * spb;
    let beat = 60.0 / 124.0 * rate;
    let off = (zero - 0.5 * rate).rem_euclid(4.0 * beat);
    assert!(
        off.min(4.0 * beat - off) < 0.02 * rate,
        "downbeat at {}",
        zero / rate
    );

    let w = unzip(&wave);
    assert_eq!(w.len(), 27 + 3 * 1024);
    assert_eq!(i64::from_be_bytes(w[..8].try_into().unwrap()), 1024);
    assert!(w[24..24 + 3 * 1024].iter().any(|&v| v > 0));

    // Playlists: tree via parentListId (0 = top level), order via the linked lists.
    let mut lists: Vec<(String, String)> = db
        .prepare(
            "SELECT p.title, IFNULL(q.title, '') FROM Playlist p \
             LEFT JOIN Playlist q ON q.id = p.parentListId ORDER BY p.id",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    lists.sort();
    let pairs: Vec<(&str, &str)> = lists
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("Friday", "Gigs"),
            ("Gigs", ""),
            ("Peak, Time", ""),
            ("Saturday", "Gigs")
        ]
    );
    let top_next: i64 = db
        .query_row(
            "SELECT nextListId FROM Playlist WHERE title = 'Gigs'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let peak: i64 = db
        .query_row(
            "SELECT id FROM Playlist WHERE title = 'Peak, Time'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(top_next, peak, "top-level order Gigs → Peak");
    let friday: i64 = db
        .query_row("SELECT id FROM Playlist WHERE title = 'Friday'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let saturday: i64 = db
        .query_row(
            "SELECT id FROM Playlist WHERE title = 'Saturday'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let next: i64 = db
        .query_row(
            "SELECT nextListId FROM Playlist WHERE id = ?",
            [friday],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(next, saturday);
    // Friday: FLAC first, then MP3; follow nextEntityId from the entity nobody points to.
    let entities: Vec<(i64, i64, i64)> = db
        .prepare("SELECT id, trackId, nextEntityId FROM PlaylistEntity WHERE listId = ?")
        .unwrap()
        .query_map([friday], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut cur = entities
        .iter()
        .find(|e| !entities.iter().any(|o| o.2 == e.0))
        .unwrap();
    let mut order = vec![cur.1];
    while cur.2 != 0 {
        cur = entities.iter().find(|e| e.0 == cur.2).unwrap();
        order.push(cur.1);
    }
    let flac = tracks.iter().find(|t| t.3 == "flac").unwrap().0;
    assert_eq!(order, [flac, mp3.0]);

    // Re-export: OpenCrate replaces its own library.
    let plan = export::plan(&lib, &options(&drive)).unwrap();
    assert_eq!(plan.summary.files_to_copy, 0);
    export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    let db = Connection::open(drive.join("Engine Library/Database2/m.db")).unwrap();
    let n: i64 = db
        .query_row("SELECT COUNT(*) FROM Track", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
}

#[test]
fn refuses_a_foreign_engine_library() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, _) = library(dir.path());
    let drive = dir.path().join("drive");
    fs::create_dir_all(drive.join("Engine Library/Database2")).unwrap();
    fs::write(drive.join("Engine Library/Database2/m.db"), b"theirs").unwrap();
    let err = export::plan(&lib, &options(&drive)).unwrap_err();
    assert!(
        err.to_string().contains("not written by OpenCrate"),
        "{err}"
    );
    assert_eq!(
        fs::read(drive.join("Engine Library/Database2/m.db")).unwrap(),
        b"theirs"
    );
}

/// Every supported schema: database version, track rows, performance data (in `PerformanceData`
/// for schema 3, in `Track` for schema 2) and playlists.
#[test]
fn every_schema_is_written_and_readable() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, _) = library(dir.path());
    for schema in export::engine::SCHEMAS {
        let drive = dir.path().join(format!("drive-{}", schema.version));
        fs::create_dir_all(&drive).unwrap();
        let mut o = options(&drive);
        o.engine_schema = Some(schema.version.to_string());
        let plan = export::plan(&lib, &o).unwrap();
        export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();

        let db = Connection::open(drive.join("Engine Library/Database2/m.db")).unwrap();
        let v: String = db
            .query_row(
                "SELECT schemaVersionMajor || '.' || schemaVersionMinor || '.' || \
                 schemaVersionPatch FROM Information",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, schema.version);
        let v3: bool = db
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'PerformanceData'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
            > 0;
        assert_eq!(v3, schema.version.starts_with('3'), "{}", schema.version);
        let sql = if v3 {
            "SELECT p.quickCues, p.beatData FROM Track t JOIN PerformanceData p \
             ON p.trackId = t.id WHERE t.fileType = 'mp3'"
        } else {
            "SELECT quickCues, beatData FROM Track WHERE fileType = 'mp3'"
        };
        let (quick, beats): (Vec<u8>, Vec<u8>) = db
            .query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        let (cues, _) = quick_cues(&quick);
        assert_eq!(cues[0].0, "Drop", "{}", schema.version);
        assert_eq!(cues[0].1, 0.5 * 44_100.0);
        assert_eq!(beat_data(&beats).2.len(), 2);
        let n: i64 = db
            .query_row("SELECT COUNT(*) FROM Track", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        let entities: i64 = db
            .query_row("SELECT COUNT(*) FROM PlaylistEntity", [], |r| r.get(0))
            .unwrap();
        assert_eq!(entities, 4, "{}", schema.version);
        assert_eq!(
            db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        let readme = fs::read_to_string(drive.join("OpenCrate/README.txt")).unwrap();
        assert!(readme.contains(schema.version), "{readme}");
    }
    let mut o = options(&dir.path().join("x"));
    o.engine_schema = Some("9.9.9".into());
    assert!(
        export::plan(&lib, &o)
            .unwrap_err()
            .to_string()
            .contains("9.9.9")
    );
}

#[test]
fn gig_cues_come_back_from_the_drive() {
    use opencrate_core::gigcues;
    let dir = tempfile::tempdir().unwrap();
    let (lib, ids) = library(dir.path());
    let drive = dir.path().join("drive");
    fs::create_dir_all(&drive).unwrap();
    let plan = export::plan(&lib, &options(&drive)).unwrap();
    export::execute_with_library(&plan, Some(&lib), &mut |_| true).unwrap();
    let db = drive.join("Engine Library/Database2/m.db");
    let before = fs::read(&db).unwrap();

    lib.set_cues(ids[0], &[Cue::hot_cue(0, 0.5)]).unwrap();
    let report = gigcues::scan(&lib, &drive).unwrap();
    assert_eq!(report.sources, ["engine"]);
    assert_eq!((report.stick_tracks, report.matched), (2, 2));
    assert_eq!(report.tracks.len(), 1);
    let t = &report.tracks[0];
    // The memory cue (on a pad in Engine) and the loop; the load cue is not on the drive.
    assert_eq!(t.added.len(), 2, "{:?}", t.added);
    let l = t.added.iter().find(|c| c.kind == CueKind::Loop).unwrap();
    assert_eq!((l.slot, l.label.as_str()), (Some(3), "Roll"));
    assert!((l.start_sec - 4.0).abs() < 0.001 && (l.length_sec - 1.935).abs() < 0.001);

    gigcues::apply(&lib, &[(t.track_id, t.cues.clone())]).unwrap();
    assert!(gigcues::scan(&lib, &drive).unwrap().tracks.is_empty());
    assert_eq!(fs::read(&db).unwrap(), before, "the drive is only read");
}
