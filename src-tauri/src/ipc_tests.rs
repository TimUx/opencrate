// SPDX-License-Identifier: GPL-3.0-or-later
//! IPC tests with Tauri's mock runtime: every command is invoked with exactly the argument
//! names and JSON shapes the UI sends (`ui/src/lib/api.ts`, `ui/src/lib/types.ts`).

use std::path::PathBuf;

use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};

use crate::commands::AppState;

struct Harness {
    _dir: tempfile::TempDir,
    _app: tauri::App<MockRuntime>,
    webview: WebviewWindow<MockRuntime>,
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures")
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let app = crate::with_commands(mock_builder())
        .build(mock_context(noop_assets()))
        .unwrap();
    app.manage(AppState::open(dir.path().join("library.sqlite")).unwrap());
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    Harness {
        _dir: dir,
        _app: app,
        webview,
    }
}

impl Harness {
    fn raw(&self, cmd: &str, args: Value) -> Result<InvokeResponseBody, Value> {
        tauri::test::get_ipc_response(
            &self.webview,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                // The app's own origin (Linux/macOS); remote origins are rejected by the ACL.
                url: if cfg!(windows) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .unwrap(),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
    }

    fn call(&self, cmd: &str, args: Value) -> Value {
        match self.raw(cmd, args) {
            Ok(body) => body.deserialize::<Value>().unwrap(),
            Err(e) => panic!("{cmd} failed: {e}"),
        }
    }
}

fn import_fixtures(h: &Harness) {
    let mixxx = fixtures().join("mixxx/mixxxdb.sqlite");
    let preview = h.call(
        "import_preview",
        json!({ "format": "mixxx", "path": mixxx }),
    );
    assert_eq!(preview["summary"]["tracks"], 3);
    let report = h.call(
        "import_apply",
        json!({ "intoFolder": "Mixxx", "replaceCues": true }),
    );
    assert_eq!(report["tracks_added"], 3);
}

#[test]
fn library_and_tree_commands() {
    let h = harness();
    assert_eq!(h.call("library_stats", json!({}))["tracks"], 0);
    import_fixtures(&h);

    let tracks = h.call("list_tracks", json!({}));
    assert_eq!(tracks.as_array().unwrap().len(), 3);
    let nodes = h.call("list_nodes", json!({}));
    let folder = nodes
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "Mixxx")
        .unwrap();
    assert_eq!(folder["kind"], "folder");

    let id = h.call(
        "create_node",
        json!({ "parent": null, "name": "Friday", "kind": "playlist" }),
    );
    let ids: Vec<i64> = tracks
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    h.call(
        "add_tracks_to_node",
        json!({ "id": id, "tracks": [ids[0], ids[1]] }),
    );
    h.call(
        "set_node_tracks",
        json!({ "id": id, "tracks": [ids[1], ids[0], ids[1]] }),
    );
    assert_eq!(
        h.call("node_tracks", json!({ "id": id })),
        json!([ids[1], ids[0], ids[1]])
    );
    h.call(
        "remove_tracks_from_node",
        json!({ "id": id, "tracks": [ids[1]] }),
    );
    assert_eq!(h.call("node_tracks", json!({ "id": id })), json!([ids[0]]));

    h.call("rename_node", json!({ "id": id, "name": "Saturday" }));
    h.call(
        "move_node",
        json!({ "id": id, "parent": folder["id"], "index": 0 }),
    );
    let moved = h.call("list_nodes", json!({}));
    let n = moved
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap();
    assert_eq!(
        (n["name"].as_str(), &n["parent_id"]),
        (Some("Saturday"), &folder["id"])
    );
    h.call("delete_node", json!({ "id": id }));
    assert!(
        h.raw("move_node", json!({ "id": id, "parent": null, "index": 0 }))
            .is_err()
    );
}

#[test]
fn track_editing_commands() {
    let h = harness();
    import_fixtures(&h);
    let tracks = h.call("list_tracks", json!({}));
    let mut track = tracks[0].clone();
    let id = track["id"].clone();

    let detail = h.call("track_detail", json!({ "id": id }));
    assert!(!detail["cues"].as_array().unwrap().is_empty());
    assert_eq!(detail["file_exists"], false);

    track["title"] = json!("Edited");
    track["rating"] = json!(9); // clamped to 5
    track["key"] = json!(21);
    let saved = h.call("update_track", json!({ "track": track }));
    assert_eq!(
        (saved["title"].as_str(), saved["rating"].as_i64()),
        (Some("Edited"), Some(5))
    );

    let cues = h.call(
        "set_cues",
        json!({
            "trackId": id,
            "cues": [{
                "id": 0, "track_id": id, "kind": "hot_cue", "slot": 0, "start_sec": 1.5,
                "length_sec": 0, "label": "Drop", "color": 0x32be44
            }, {
                "id": 0, "track_id": id, "kind": "loop", "slot": null, "start_sec": 8.0,
                "length_sec": 3.87, "label": "", "color": null
            }]
        }),
    );
    assert_eq!(cues.as_array().unwrap().len(), 2);
    assert!(cues[0]["id"].as_i64().unwrap() > 0);

    let original = h.call("track_detail", json!({ "id": id }));
    h.call(
        "set_beat_markers",
        json!({ "trackId": id, "markers": [{ "position_sec": 0.1, "bpm": 124.0, "beat_in_bar": 1 }], "bpm": 124.0 }),
    );
    let detail = h.call("track_detail", json!({ "id": id }));
    assert_eq!(detail["beat_markers"][0]["bpm"], 124.0);
    assert_eq!(detail["track"]["bpm"], 124.0);

    // Undo the grid edit (grid and BPM together), then redo it.
    let info = h.call("history_info", json!({}));
    assert_eq!(info["undo"], "set_beat_markers");
    let r = h.call("undo", json!({}));
    assert_eq!(r["action"], "set_beat_markers");
    assert_eq!(r["history"]["redo"], "set_beat_markers");
    let detail = h.call("track_detail", json!({ "id": id }));
    assert_eq!(detail["beat_markers"], original["beat_markers"]);
    assert_eq!(detail["track"]["bpm"], original["track"]["bpm"]);
    h.call("redo", json!({}));
    let detail = h.call("track_detail", json!({ "id": id }));
    assert_eq!(detail["track"]["bpm"], 124.0);

    // The fixtures have no cover: empty raw response.
    match h
        .raw("track_cover", json!({ "id": id, "size": 256 }))
        .unwrap()
    {
        InvokeResponseBody::Raw(b) => assert!(b.is_empty()),
        other => panic!("expected raw bytes, got {other:?}"),
    }

    // No waveform yet: empty raw response.
    match h.raw("track_waveform", json!({ "id": id })).unwrap() {
        InvokeResponseBody::Raw(b) => assert!(b.is_empty()),
        other => panic!("expected raw bytes, got {other:?}"),
    }

    assert_eq!(
        h.call("format_key", json!({ "key": 21, "notation": "camelot" })),
        "8A"
    );
    assert_eq!(h.call("parse_key", json!({ "text": "8A" })), 21);
    h.call("delete_tracks", json!({ "ids": [id] }));
    assert_eq!(
        h.call("list_tracks", json!({})).as_array().unwrap().len(),
        2
    );
    h.call("undo", json!({}));
    assert_eq!(
        h.call("list_tracks", json!({})).as_array().unwrap().len(),
        3
    );
}

#[test]
fn analysis_and_waveform() {
    let h = harness();
    let dir = tempfile::tempdir().unwrap();
    let m3u = dir.path().join("fixtures.m3u8");
    let flac = fixtures()
        .join("audio/loop_124_am.flac")
        .canonicalize()
        .unwrap();
    std::fs::write(&m3u, format!("#EXTM3U\n{}\n", flac.display())).unwrap();
    h.call("import_preview", json!({ "format": "m3u", "path": m3u }));
    h.call(
        "import_apply",
        json!({ "intoFolder": null, "replaceCues": false }),
    );
    let id = h.call("list_tracks", json!({}))[0]["id"].clone();

    let report = h.call(
        "analyze_tracks",
        json!({ "request": { "tracks": [id], "overwrite": false, "bpm_min": 85.0, "bpm_max": 175.0, "backend": "cpu" } }),
    );
    assert_eq!(report["analyzed"], 1);
    let detail = h.call("track_detail", json!({ "id": id }));
    assert_eq!(detail["track"]["bpm"], 124.0);
    assert_eq!(detail["track"]["key"], 21);
    assert_eq!(detail["file_exists"], true);

    let quality = h.call("quality_check", json!({ "tracks": [] }));
    assert_eq!(quality["checked"], 1);
    assert_eq!(quality["cancelled"], false);

    match h.raw("track_waveform", json!({ "id": id })).unwrap() {
        InvokeResponseBody::Raw(b) => {
            assert_eq!(
                u32::from_le_bytes(b[0..4].try_into().unwrap()),
                1,
                "version"
            );
            let overview = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
            assert_eq!(overview, 4000);
            assert_eq!(
                b.len() - 8 - overview,
                4 * 1800,
                "12 s × 150 points × 4 bytes"
            );
        }
        other => panic!("expected raw bytes, got {other:?}"),
    }

    // 12 s are too short for a structure: the track counts, no cues are added.
    let report = h.call("auto_cues", json!({ "tracks": [id], "replace": false }));
    assert_eq!(
        (report["tracks"].clone(), report["cues_set"].clone()),
        (json!(1), json!(0))
    );
}

#[test]
fn export_commands_take_the_ui_options() {
    let h = harness();
    import_fixtures(&h);
    let out = tempfile::tempdir().unwrap();
    let options = json!({
        "format": "traktor",
        "out_dir": out.path(),
        "export_dir": "OpenCrate",
        "target_os": "windows",
        "volume": "E:",
        "copy_files": null,
        "music_dir": "Music",
        "path_maps": [{ "from": "/music", "to": "E:/Music" }],
        "selection": [],
        "root_folder": null,
        "analysis_lock": true,
        "volume_id": null,
        "m3u_relative": null,
        "mp3_offset_ms": 0.0
    });
    let preview = h.call("export_preview", json!({ "options": options }));
    assert_eq!(preview["summary"]["tracks"], 3);
    let report = h.call("export_run", json!({ "options": options }));
    assert_eq!(report["cancelled"], false);
    assert!(out.path().join("OpenCrate/traktor.nml").is_file());
    assert!(out.path().join("OpenCrate/LIESMICH.txt").is_file());

    // macOS target and copy layout use the UI's enum spellings.
    let mut mac = options.clone();
    mac["target_os"] = json!("mac_os");
    mac["volume"] = json!("STICK");
    mac["copy_files"] = json!("playlist");
    h.call("export_preview", json!({ "options": mac }));

    let mut mixxx = options.clone();
    mixxx["format"] = json!("mixxx");
    mixxx["target_os"] = json!("linux");
    mixxx["volume"] = json!(null);
    mixxx["path_maps"] = json!([]);
    h.call("export_run", json!({ "options": mixxx }));

    let mut cdj = options.clone();
    cdj["format"] = json!("rekordbox_usb");
    cdj["path_maps"] = json!([]);
    let preview = h.call("export_preview", json!({ "options": cdj }));
    // The fixture's files do not exist on the "stick", so nothing can be mapped.
    assert_eq!(preview["summary"]["tracks"], 0);
    assert!(out.path().join("OpenCrate/Mixxx/mixxxdb.sqlite").is_file());

    // Serato: the new option is accepted; without it the default (copies only) applies.
    let mut serato = cdj.clone();
    serato["format"] = json!("serato");
    serato["serato_tag_originals"] = json!(false);
    h.call("export_preview", json!({ "options": serato }));
    serato
        .as_object_mut()
        .unwrap()
        .remove("serato_tag_originals");
    h.call("export_preview", json!({ "options": serato }));
    serato["format"] = json!("engine_dj");
    let preview = h.call("export_preview", json!({ "options": serato }));
    assert_eq!(preview["summary"]["tracks"], 0);
}

#[test]
fn folder_import() {
    let h = harness();
    let dir = tempfile::tempdir().unwrap();
    let set = dir.path().join("Set");
    std::fs::create_dir_all(set.join("Warm Up")).unwrap();
    std::fs::create_dir_all(set.join("Peak")).unwrap();
    for (src, dst) in [
        ("loop_124_am.flac", "Warm Up/a.flac"),
        ("loop_124_am.mp3", "Warm Up/b.mp3"),
        ("loop_124_am.m4a", "Peak/c.m4a"),
        ("loop_124_am.ogg", "Peak/d.ogg"),
    ] {
        std::fs::copy(fixtures().join("audio").join(src), set.join(dst)).unwrap();
    }

    let preview = h.call(
        "import_preview",
        json!({ "format": "folder", "path": set, "lists": "tree" }),
    );
    assert_eq!(preview["summary"]["tracks"], 4);
    assert_eq!(preview["summary"]["crates"], 2);
    assert_eq!(preview["summary"]["folders"], 1);
    assert_eq!(preview["warnings"].as_array().unwrap().len(), 0);
    let report = h.call(
        "import_apply",
        json!({ "intoFolder": null, "replaceCues": false }),
    );
    assert_eq!(report["tracks_added"], 4);
    let nodes = h.call("list_nodes", json!({}));
    let mut names: Vec<&str> = nodes
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["Peak", "Set", "Warm Up"]);

    // Importing again updates instead of duplicating.
    h.call(
        "import_preview",
        json!({ "format": "folder", "path": set, "lists": "single" }),
    );
    let report = h.call(
        "import_apply",
        json!({ "intoFolder": null, "replaceCues": false }),
    );
    assert_eq!(
        (
            report["tracks_added"].clone(),
            report["tracks_updated"].clone()
        ),
        (json!(0), json!(4))
    );
    assert_eq!(
        h.call("list_tracks", json!({})).as_array().unwrap().len(),
        4
    );
}

#[test]
fn tags_apply_is_one_undo_step() {
    let h = harness();
    import_fixtures(&h);
    let tracks = h.call("list_tracks", json!({}));
    let (a, b) = (tracks[0]["id"].clone(), tracks[1]["id"].clone());
    let before = (tracks[0]["album"].clone(), tracks[1]["genre"].clone());
    let changed = h.call(
        "tags_apply",
        json!({ "updates": [
            { "track_id": a, "recording_id": "rec-1", "title": null, "artist": null,
              "album": "Found Album", "genre": null, "year": 1999, "track_no": null },
            { "track_id": b, "recording_id": null, "title": null, "artist": null,
              "album": null, "genre": "Found Genre", "year": null, "track_no": null }
        ]}),
    );
    assert_eq!(changed, 2);
    let detail = h.call("track_detail", json!({ "id": a }));
    assert_eq!(detail["track"]["album"], "Found Album");
    assert_eq!(detail["track"]["year"], 1999);

    let undone = h.call("undo", json!({}));
    assert_eq!(undone["action"], "tags_apply");
    let tracks = h.call("list_tracks", json!({}));
    let by_id = |id: &Value| {
        tracks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == *id)
            .unwrap()
            .clone()
    };
    assert_eq!(
        (by_id(&a)["album"].clone(), by_id(&b)["genre"].clone()),
        before
    );
}

#[test]
fn merging_duplicates_is_one_undo_step() {
    let h = harness();
    import_fixtures(&h);
    let tracks = h.call("list_tracks", json!({}));
    let n = tracks.as_array().unwrap().len();
    let (a, b) = (tracks[0]["id"].clone(), tracks[1]["id"].clone());
    let groups = h.call("duplicates_find", json!({}));
    assert!(groups.is_array());

    let removed = h.call(
        "duplicates_merge",
        json!({ "merges": [{ "keep": a, "remove": [b] }] }),
    );
    assert_eq!(removed, 1);
    assert_eq!(
        h.call("list_tracks", json!({})).as_array().unwrap().len(),
        n - 1
    );

    let undone = h.call("undo", json!({}));
    assert_eq!(undone["action"], "merge_duplicates");
    assert_eq!(
        h.call("list_tracks", json!({})).as_array().unwrap().len(),
        n
    );
}

#[test]
fn editing_several_tracks_is_one_undo_step() {
    let h = harness();
    import_fixtures(&h);
    let tracks = h.call("list_tracks", json!({}));
    let ids: Vec<Value> = tracks
        .as_array()
        .unwrap()
        .iter()
        .take(2)
        .map(|t| t["id"].clone())
        .collect();
    let saved = h.call(
        "update_tracks",
        json!({ "ids": ids, "changes": [{ "genre": "Minimal" }, { "year": null }, { "rating": 7 }, { "color": 255 }] }),
    );
    for t in saved.as_array().unwrap() {
        assert_eq!(t["genre"], "Minimal");
        assert_eq!(t["year"], Value::Null);
        assert_eq!(t["rating"], 5);
        assert_eq!(t["color"], 255);
    }
    let undone = h.call("undo", json!({}));
    assert_eq!(undone["action"], "update_tracks");
    let after = h.call("list_tracks", json!({}));
    assert_eq!(after[0]["genre"], tracks[0]["genre"]);
    assert_eq!(after[1]["rating"], tracks[1]["rating"]);
}

#[test]
fn backups_and_restore() {
    let h = harness();
    import_fixtures(&h);
    let list = h.call("backup_list", json!({}));
    let automatic = list["backups"].as_array().unwrap().len();
    assert_eq!(automatic, 1, "backup before the import");
    assert_eq!(list["backups"][0]["reason"], "import");

    let mine = h.call("backup_create", json!({}));
    assert_eq!(mine["reason"], "manual");
    let tracks = h.call("list_tracks", json!({}));
    let ids: Vec<Value> = tracks
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].clone())
        .collect();
    h.call("delete_tracks", json!({ "ids": ids }));
    assert_eq!(
        h.call("list_tracks", json!({})).as_array().unwrap().len(),
        0
    );

    h.call("backup_restore", json!({ "path": mine["path"] }));
    assert_eq!(
        h.call("list_tracks", json!({})).as_array().unwrap().len(),
        3
    );
    let undo = h.call("history_info", json!({}));
    assert_eq!(undo["undo"], Value::Null);
    let list = h.call("backup_list", json!({}));
    assert!(
        list["backups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["reason"] == "before_restore")
    );

    // Only files from the backup folder.
    assert!(
        h.raw("backup_restore", json!({ "path": "/etc/passwd" }))
            .is_err()
    );
    assert!(
        h.raw("backup_delete", json!({ "path": "/etc/passwd" }))
            .is_err()
    );
    h.call("backup_delete", json!({ "path": mine["path"] }));
}

#[test]
fn watch_folders_import_new_files() {
    let h = harness();
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    std::fs::create_dir_all(&music).unwrap();
    let report = h.call(
        "watch_scan",
        json!({ "folders": [music, dir.path().join("gone")], "lists": "tree" }),
    );
    assert_eq!(report["tracks_added"], 0);
    assert_eq!(report["unavailable"].as_array().unwrap().len(), 1);

    std::fs::copy(
        fixtures().join("audio/loop_124_am.mp3"),
        music.join("a.mp3"),
    )
    .unwrap();
    let report = h.call(
        "watch_scan",
        json!({ "folders": [music], "lists": "single" }),
    );
    assert_eq!(report["tracks_added"], 1);
    assert_eq!(
        h.call("list_tracks", json!({})).as_array().unwrap().len(),
        1
    );
    let report = h.call(
        "watch_scan",
        json!({ "folders": [music], "lists": "single" }),
    );
    assert_eq!(report["tracks_added"], 0);
}

#[test]
fn gig_cues_are_one_undo_step() {
    let h = harness();
    import_fixtures(&h);
    // A folder without an export is refused.
    let empty = tempfile::tempdir().unwrap();
    assert!(
        h.raw(
            "gig_cues_scan",
            json!({ "root": empty.path().to_string_lossy() })
        )
        .is_err()
    );

    let id = h.call("list_tracks", json!({}))[0]["id"].clone();
    let before = h.call("track_detail", json!({ "id": id }))["cues"].clone();
    let cue = json!({ "id": 0, "track_id": 0, "kind": "hot_cue", "slot": 7, "start_sec": 1.5,
                      "length_sec": 0.0, "label": "Gig", "color": null });
    let n = h.call(
        "gig_cues_apply",
        json!({ "tracks": [{ "track_id": id, "cues": [cue] }] }),
    );
    assert_eq!(n, 1);
    let cues = h.call("track_detail", json!({ "id": id }))["cues"].clone();
    assert_eq!(cues[0]["label"], "Gig");
    assert_eq!(h.call("undo", json!({}))["action"], "gig_cues");
    assert_eq!(h.call("track_detail", json!({ "id": id }))["cues"], before);
}

#[test]
fn smart_playlists_follow_edits_in_the_same_undo_step() {
    let h = harness();
    import_fixtures(&h);
    let rules = json!({ "conditions": [{ "type": "rating", "min": 5 }] });
    let id = h.call(
        "smart_create",
        json!({ "parent": null, "name": "Top", "rules": rules }),
    );
    let before = h
        .call("node_tracks", json!({ "id": id }))
        .as_array()
        .unwrap()
        .len();
    assert!(
        h.call("list_nodes", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == id && n["smart"] == true)
    );
    assert_eq!(h.call("smart_preview", json!({ "rules": rules })), before);

    // Rating a track 5 stars puts it into the list; undo takes both back.
    let tracks = h.call("list_tracks", json!({}));
    let mut t = tracks
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["rating"].as_i64() != Some(5))
        .unwrap()
        .clone();
    t["rating"] = json!(5);
    h.call("update_track", json!({ "track": t }));
    assert_eq!(
        h.call("node_tracks", json!({ "id": id }))
            .as_array()
            .unwrap()
            .len(),
        before + 1
    );
    h.call("undo", json!({}));
    assert_eq!(
        h.call("node_tracks", json!({ "id": id }))
            .as_array()
            .unwrap()
            .len(),
        before
    );

    // Tracks are not added by hand.
    assert!(
        h.raw(
            "add_tracks_to_node",
            json!({ "id": id, "tracks": [t["id"]] })
        )
        .is_err()
    );
    h.call("smart_detach", json!({ "id": id }));
    assert_eq!(h.call("smart_rules", json!({ "id": id })), Value::Null);
}

#[test]
fn energy_and_planner() {
    let h = harness();
    import_fixtures(&h);
    let tracks = h.call("list_tracks", json!({}));
    let ids: Vec<Value> = tracks
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].clone())
        .collect();
    // The fixtures are not analysed: nothing to estimate from.
    let r = h.call(
        "energy_estimate",
        json!({ "tracks": ids, "overwrite": false }),
    );
    assert_eq!(r["not_analyzed"], ids.len());

    let mut t = tracks[0].clone();
    t["energy"] = json!(14); // clamped to 10
    assert_eq!(h.call("update_track", json!({ "track": t }))["energy"], 10);

    let list = h.call(
        "plan_next",
        json!({ "from": ids[0], "options": { "direction": "up", "exclude": [ids[1]] } }),
    );
    let list = list.as_array().unwrap();
    assert!(
        list.iter()
            .all(|s| s["track_id"] != ids[0] && s["track_id"] != ids[1])
    );
    assert!(
        list.windows(2)
            .all(|w| w[0]["score"].as_f64() >= w[1]["score"].as_f64())
    );
}
