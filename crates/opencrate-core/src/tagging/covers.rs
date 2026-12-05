// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers for tracks without one, from the Cover Art Archive.
//!
//! The track's release group is found like in the tag lookup: through its stored MusicBrainz
//! recording id, else by a search for artist and title that has to match well (score ≥ 0.9). The
//! release group's front cover (500 px) goes into the cover cache, where [`crate::cover::find`]
//! picks it up for the table, the panel and the exports. Tracks that already have an embedded or
//! folder cover are skipped.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use super::musicbrainz::Client;
use super::{LookupOptions, SOURCE, lookup_one};
use crate::Result;
use crate::cover;
use crate::db::Library;
use crate::model::TrackId;

/// Smallest match score for using a searched recording's cover.
const MIN_SCORE: f64 = 0.9;

#[derive(Debug, Clone, Default, Serialize)]
pub struct CoverProgress {
    pub done: usize,
    pub total: usize,
    pub found: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CoverReport {
    pub checked: usize,
    /// Tracks that already had a cover (embedded, folder or downloaded before).
    pub had_cover: usize,
    pub found: usize,
    /// No sure match on MusicBrainz, or the release has no cover in the archive.
    pub not_found: usize,
    pub failed: Vec<(TrackId, String)>,
    pub cancelled: bool,
}

/// Downloads covers for `ids` into `cache`.
pub fn fetch(
    lib: &Library,
    ids: &[TrackId],
    cache: &Path,
    acoustid_key: Option<String>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&CoverProgress),
) -> Result<CoverReport> {
    let mut client = Client::new(acoustid_key.clone());
    let opts = LookupOptions {
        acoustid_key,
        always_fingerprint: false,
        max_candidates: 1,
    };
    let mut report = CoverReport::default();
    for (i, &id) in ids.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        progress(&CoverProgress {
            done: i,
            total: ids.len(),
            found: report.found,
        });
        let Some(track) = lib.track(id)? else {
            continue;
        };
        report.checked += 1;
        let audio = Path::new(&track.path);
        if cover::own(audio).is_some() || cover::cached_file(cache, audio).is_some() {
            report.had_cover += 1;
            continue;
        }
        let known = lib
            .track_sources(id)?
            .into_iter()
            .find(|s| s.app == SOURCE)
            .map(|s| s.external_id);
        let result = (|| -> Result<bool> {
            let candidates = lookup_one(&mut client, &track, known.as_deref(), &opts)?;
            let Some(best) = candidates
                .into_iter()
                .find(|c| known.is_some() || c.score >= MIN_SCORE)
            else {
                return Ok(false);
            };
            let mut image = None;
            if let Some(rg) = &best.release_group_id {
                image = client.cover("release-group", rg)?;
            }
            if image.is_none()
                && let Some(rel) = &best.release_id
            {
                image = client.cover("release", rel)?;
            }
            match image {
                Some(data) => {
                    cover::store_cached(cache, audio, &data)?;
                    Ok(true)
                }
                None => Ok(false),
            }
        })();
        match result {
            Ok(true) => report.found += 1,
            Ok(false) => report.not_found += 1,
            Err(e) => report.failed.push((id, e.to_string())),
        }
    }
    progress(&CoverProgress {
        done: ids.len(),
        total: ids.len(),
        found: report.found,
    });
    Ok(report)
}
