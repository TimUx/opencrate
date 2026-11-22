// SPDX-License-Identifier: GPL-3.0-or-later
//! M3U8 importer against `tests/fixtures/m3u/Friday Set.m3u8`.

use std::path::PathBuf;

use opencrate_core::import::m3u;
use opencrate_core::model::NodeKind;

#[test]
fn reads_playlist_file() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/m3u");
    let lib = m3u::read(&dir.join("Friday Set.m3u8")).unwrap();
    assert_eq!(lib.app, "m3u");
    assert_eq!(lib.nodes.len(), 1);
    assert_eq!(
        (lib.nodes[0].name.as_str(), lib.nodes[0].kind),
        ("Friday Set", NodeKind::Playlist)
    );
    assert_eq!(lib.nodes[0].tracks, [0, 1, 2]);
    let first = PathBuf::from(&lib.tracks[0].track.path);
    assert!(
        first.ends_with("tests/fixtures/House/Artist A - Track One.mp3"),
        "{first:?}"
    );
    assert_eq!(
        lib.tracks[1].track.path,
        "E:/Music/Techno/Artist B - Tempo Change.flac"
    );
    assert_eq!(lib.tracks[2].track.title, "Mac Track #ä");
    assert!(lib.tracks.iter().all(|t| t.track.missing));
}
