// SPDX-License-Identifier: GPL-3.0-or-later
//! MusicBrainz (recordings) and AcoustID (fingerprint → recording ids) web services.
//!
//! Both are free; MusicBrainz allows one request per second and AcoustID three, so the client
//! waits between requests. Responses are parsed leniently from JSON: missing fields stay empty.
//! - <https://musicbrainz.org/doc/MusicBrainz_API>
//! - <https://acoustid.org/webservice>

use std::time::{Duration, Instant};

use serde_json::Value;

use super::fingerprint::Fingerprint;
use super::{Candidate, MatchKind};
use crate::{Error, Result};

const MB: &str = "https://musicbrainz.org/ws/2";
const ACOUSTID: &str = "https://api.acoustid.org/v2/lookup";
const CAA: &str = "https://coverartarchive.org";
/// Largest cover accepted (bytes).
const MAX_COVER: u64 = 8 << 20;
const USER_AGENT: &str = concat!(
    "OpenCrate/",
    env!("CARGO_PKG_VERSION"),
    " ( https://github.com/TimUx/opencrate )"
);

pub struct Client {
    agent: ureq::Agent,
    acoustid_key: Option<String>,
    last_mb: Option<Instant>,
    last_acoustid: Option<Instant>,
    last_caa: Option<Instant>,
}

impl Client {
    pub fn new(acoustid_key: Option<String>) -> Self {
        let agent = ureq::Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            agent,
            acoustid_key: acoustid_key.filter(|k| !k.trim().is_empty()),
            last_mb: None,
            last_acoustid: None,
            last_caa: None,
        }
    }

    pub fn has_acoustid(&self) -> bool {
        self.acoustid_key.is_some()
    }

    fn wait(last: &mut Option<Instant>, gap: Duration) {
        if let Some(t) = *last {
            let since = t.elapsed();
            if since < gap {
                std::thread::sleep(gap - since);
            }
        }
        *last = Some(Instant::now());
    }

    /// GET on MusicBrainz; `None` for 404. When the service is busy (503) it waits and retries a
    /// few times, honouring `Retry-After`.
    fn mb_get(&mut self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>> {
        const ATTEMPTS: u32 = 5;
        for attempt in 1..=ATTEMPTS {
            Self::wait(&mut self.last_mb, Duration::from_millis(1100));
            let mut req = self.agent.get(format!("{MB}/{path}")).query("fmt", "json");
            for (k, v) in query {
                req = req.query(*k, *v);
            }
            let mut resp = req.call().map_err(http)?;
            match resp.status().as_u16() {
                200 => {
                    let body = resp.body_mut().read_to_string().map_err(http)?;
                    return serde_json::from_str(&body)
                        .map(Some)
                        .map_err(|e| Error::Invalid(format!("MusicBrainz: {e}")));
                }
                404 => return Ok(None),
                503 | 429 if attempt < ATTEMPTS => {
                    let retry_after = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.trim().parse::<u64>().ok());
                    let secs = retry_after.unwrap_or(1 << attempt).min(30);
                    std::thread::sleep(Duration::from_secs(secs));
                }
                s => return Err(Error::Invalid(format!("MusicBrainz: HTTP {s}"))),
            }
        }
        Err(Error::Invalid(
            "MusicBrainz: service busy, try again later".into(),
        ))
    }

    /// Front cover (500 px) of a release group or release from the Cover Art Archive; `None` when
    /// it has none. `kind` is `release-group` or `release`.
    pub fn cover(&mut self, kind: &str, id: &str) -> Result<Option<Vec<u8>>> {
        // The archive has no fixed rate limit; stay polite anyway.
        Self::wait(&mut self.last_caa, Duration::from_millis(300));
        let mut resp = self
            .agent
            .get(format!("{CAA}/{kind}/{id}/front-500"))
            .call()
            .map_err(http)?;
        match resp.status().as_u16() {
            200 => Ok(Some(
                resp.body_mut()
                    .with_config()
                    .limit(MAX_COVER)
                    .read_to_vec()
                    .map_err(http)?,
            )),
            404 => Ok(None),
            s => Err(Error::Invalid(format!("Cover Art Archive: HTTP {s}"))),
        }
    }

    /// Recording by MusicBrainz id, with artists, releases and genres.
    pub fn recording(&mut self, id: &str) -> Result<Option<Candidate>> {
        let v = self.mb_get(
            &format!("recording/{id}"),
            &[("inc", "artist-credits+releases+release-groups+media+genres")],
        )?;
        Ok(v.and_then(|v| parse_recording(&v)))
    }

    /// Full-text search for a recording; scores 0…1.
    pub fn search(&mut self, artist: &str, title: &str) -> Result<Vec<Candidate>> {
        let query = search_query(artist, title);
        let Some(v) = self.mb_get("recording", &[("query", &query), ("limit", "10")])? else {
            return Ok(Vec::new());
        };
        Ok(parse_search(&v))
    }

    /// Genre of a release group (recordings rarely have their own), or "".
    pub fn release_group_genre(&mut self, id: &str) -> Result<String> {
        Ok(self
            .mb_get(&format!("release-group/{id}"), &[("inc", "genres")])?
            .map(|v| top_genre(&v))
            .unwrap_or_default())
    }

    /// Recording ids for a fingerprint with AcoustID's scores (0…1), best first.
    pub fn acoustid(&mut self, fp: &Fingerprint) -> Result<Vec<(String, f64)>> {
        let Some(key) = self.acoustid_key.clone() else {
            return Ok(Vec::new());
        };
        Self::wait(&mut self.last_acoustid, Duration::from_millis(350));
        let duration = format!("{}", fp.duration_sec.round() as i64);
        let mut resp = self
            .agent
            .post(ACOUSTID)
            .send_form([
                ("client", key.as_str()),
                ("duration", duration.as_str()),
                ("fingerprint", fp.fingerprint.as_str()),
                ("meta", "recordingids"),
                ("format", "json"),
            ])
            .map_err(http)?;
        let body = resp.body_mut().read_to_string().map_err(http)?;
        let v: Value =
            serde_json::from_str(&body).map_err(|e| Error::Invalid(format!("AcoustID: {e}")))?;
        parse_acoustid(&v)
    }
}

fn http(e: ureq::Error) -> Error {
    Error::Invalid(format!("network: {e}"))
}

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn artist_credit(v: &Value) -> String {
    v.get("artist-credit")
        .and_then(Value::as_array)
        .map(|credits| {
            credits
                .iter()
                .map(|c| format!("{}{}", text(c, "name"), text_raw(c, "joinphrase")))
                .collect::<String>()
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

/// Like [`text`] but keeps the spaces (join phrases such as " & ").
fn text_raw(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Compilations and DJ mixes: the track appears there, but it is not its original release.
fn is_compilation(release: &Value) -> bool {
    release
        .get("release-group")
        .and_then(|g| g.get("secondary-types"))
        .and_then(Value::as_array)
        .is_some_and(|t| {
            t.iter()
                .any(|x| matches!(x.as_str(), Some("Compilation" | "DJ-mix")))
        })
}

/// The release to take album, year and track number from: official ones first, then the
/// artist's own releases before compilations, then the earliest date.
fn best_release(releases: &[Value]) -> Option<&Value> {
    releases.iter().min_by_key(|r| {
        let official = text(r, "status") == "Official";
        let date = text(r, "date");
        (!official, is_compilation(r), date.is_empty(), date)
    })
}

fn track_number(release: &Value) -> Option<u32> {
    let media = release.get("media")?.as_array()?;
    media.iter().find_map(|m| {
        // Lookups use "tracks", searches "track".
        let tracks = m
            .get("tracks")
            .or_else(|| m.get("track"))
            .and_then(Value::as_array)?;
        let t = tracks.first()?;
        t.get("number")
            .and_then(Value::as_str)
            .and_then(|n| n.trim().parse().ok())
            .or_else(|| t.get("position").and_then(Value::as_u64).map(|p| p as u32))
            .filter(|&n| n > 0)
    })
}

/// "deep house" → "Deep House"
fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn top_genre(v: &Value) -> String {
    v.get("genres")
        .and_then(Value::as_array)
        .and_then(|g| {
            g.iter()
                .max_by_key(|x| x.get("count").and_then(Value::as_u64).unwrap_or(0))
                .map(|x| title_case(&text(x, "name")))
        })
        .unwrap_or_default()
}

pub(crate) fn parse_recording(v: &Value) -> Option<Candidate> {
    let id = text(v, "id");
    if id.is_empty() {
        return None;
    }
    let releases = v
        .get("releases")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let release = best_release(releases);
    Some(Candidate {
        recording_id: id,
        release_id: release.map(|r| text(r, "id")).filter(|s| !s.is_empty()),
        release_group_id: release
            .and_then(|r| r.get("release-group"))
            .map(|g| text(g, "id"))
            .filter(|s| !s.is_empty()),
        compilation: release.is_some_and(is_compilation),
        title: text(v, "title"),
        artist: artist_credit(v),
        album: release.map(|r| text(r, "title")).unwrap_or_default(),
        year: release.and_then(|r| crate::import::util::parse_year(&text(r, "date"))),
        track_no: release.and_then(track_number),
        genre: top_genre(v),
        duration_sec: v
            .get("length")
            .and_then(Value::as_f64)
            .map(|ms| ms / 1000.0),
        score: 1.0,
        via: MatchKind::Known,
        fill: Vec::new(),
    })
}

pub(crate) fn parse_search(v: &Value) -> Vec<Candidate> {
    v.get("recordings")
        .and_then(Value::as_array)
        .map(|recs| {
            recs.iter()
                .filter_map(|r| {
                    let score = r.get("score").and_then(Value::as_f64).unwrap_or(0.0) / 100.0;
                    parse_recording(r).map(|c| Candidate {
                        score,
                        via: MatchKind::Search,
                        ..c
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn parse_acoustid(v: &Value) -> Result<Vec<(String, f64)>> {
    if text(v, "status") != "ok" {
        let msg = v
            .get("error")
            .map(|e| text(e, "message"))
            .unwrap_or_else(|| "unknown error".into());
        return Err(Error::Invalid(format!("AcoustID: {msg}")));
    }
    let mut out: Vec<(String, f64)> = Vec::new();
    for r in v
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let score = r.get("score").and_then(Value::as_f64).unwrap_or(0.0);
        for rec in r
            .get("recordings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = text(rec, "id");
            if !id.is_empty() && !out.iter().any(|(x, _)| *x == id) {
                out.push((id, score));
            }
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(out)
}

/// Lucene query for a recording search. Mix names like "(Original Mix)" are dropped, because
/// MusicBrainz titles rarely carry them.
pub(crate) fn search_query(artist: &str, title: &str) -> String {
    fn quote(s: &str) -> String {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
    let mut t = title.trim().to_string();
    for suffix in ["(Original Mix)", "(Original)", "[Original Mix]"] {
        if let Some(stripped) = t.strip_suffix(suffix) {
            t = stripped.trim().to_string();
        }
    }
    if artist.trim().is_empty() {
        format!("recording:{}", quote(&t))
    } else {
        format!(
            "recording:{} AND artist:{}",
            quote(&t),
            quote(artist.trim())
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn recording() -> Value {
        json!({
            "id": "rec-1",
            "title": "Strings of Life",
            "length": 397_000,
            "artist-credit": [
                { "name": "Rhythim Is Rhythim", "joinphrase": " & " },
                { "name": "Derrick May", "joinphrase": "" }
            ],
            "releases": [
                { "id": "rel-comp", "title": "Some Compilation", "status": "Official", "date": "1986",
                  "release-group": { "id": "rg-comp", "secondary-types": ["Compilation"] },
                  "media": [{ "position": 1, "tracks": [{ "number": "7", "position": 7 }] }] },
                { "id": "rel-bootleg", "title": "Bootleg", "status": "Bootleg", "date": "1985" },
                { "id": "rel-orig", "title": "Strings of Life", "status": "Official", "date": "1987-05",
                  "release-group": { "id": "rg-orig", "primary-type": "Single", "secondary-types": [] },
                  "media": [{ "position": 1, "tracks": [{ "number": "A1", "position": 1 }] }] }
            ],
            "genres": [{ "name": "techno", "count": 2 }, { "name": "detroit techno", "count": 5 }]
        })
    }

    #[test]
    fn recording_lookup() {
        let c = parse_recording(&recording()).unwrap();
        assert_eq!(c.recording_id, "rec-1");
        assert_eq!(c.title, "Strings of Life");
        assert_eq!(c.artist, "Rhythim Is Rhythim & Derrick May");
        // Official, own release; vinyl side "A1" falls back to the position.
        assert_eq!(c.release_id.as_deref(), Some("rel-orig"));
        // The older compilation loses against the artist's own release.
        assert_eq!(c.release_group_id.as_deref(), Some("rg-orig"));
        assert!(!c.compilation);
        assert_eq!(c.album, "Strings of Life");
        assert_eq!(c.year, Some(1987));
        assert_eq!(c.track_no, Some(1));
        assert_eq!(c.genre, "Detroit Techno");
        assert_eq!(c.duration_sec, Some(397.0));
    }

    #[test]
    fn search_results() {
        let mut r = recording();
        r["score"] = json!(87);
        r["releases"][0]["media"][0] = json!({ "position": 1, "track": [{ "number": "7" }] });
        let v = json!({ "recordings": [r, { "title": "no id" }] });
        let c = parse_search(&v);
        assert_eq!(c.len(), 1);
        assert!((c[0].score - 0.87).abs() < 1e-9);
        assert_eq!(c[0].via, MatchKind::Search);
    }

    #[test]
    fn acoustid_results() {
        let v = json!({ "status": "ok", "results": [
            { "id": "a", "score": 0.6, "recordings": [{ "id": "r2" }] },
            { "id": "b", "score": 0.95, "recordings": [{ "id": "r1" }, { "id": "r2" }] },
            { "id": "c", "score": 0.9 }
        ]});
        assert_eq!(
            parse_acoustid(&v).unwrap(),
            [("r1".to_string(), 0.95), ("r2".to_string(), 0.6)]
        );
        let err =
            json!({ "status": "error", "error": { "code": 4, "message": "invalid API key" } });
        assert!(
            parse_acoustid(&err)
                .unwrap_err()
                .to_string()
                .contains("invalid API key")
        );
    }

    #[test]
    fn query_escaping() {
        assert_eq!(
            search_query("Artist \"X\"", "Track (Original Mix)"),
            r#"recording:"Track" AND artist:"Artist \"X\"""#
        );
        assert_eq!(search_query(" ", "A\\B"), r#"recording:"A\\B""#);
    }
}
