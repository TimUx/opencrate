// SPDX-License-Identifier: GPL-3.0-or-later
//! Paths as they look on the *target* computer, and file-name sanitising for USB sticks.

use serde::{Deserialize, Serialize};

/// Operating system of the computer the export is meant for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetOs {
    Windows,
    MacOs,
    Linux,
}

impl TargetOs {
    /// The OS OpenCrate is running on.
    pub fn host() -> Self {
        if cfg!(windows) {
            TargetOs::Windows
        } else if cfg!(target_os = "macos") {
            TargetOs::MacOs
        } else {
            TargetOs::Linux
        }
    }
}

/// Volume name Traktor uses for the macOS start-up disk when a path is not below `/Volumes`.
pub const MAC_STARTUP_VOLUME: &str = "Macintosh HD";

/// An absolute file path on the target computer, split into volume, directories and file name.
///
/// - Windows: `volume` is the drive (`E:`); native form `E:\Music\a.mp3`.
/// - macOS: `volume` is the volume name (`STICK`, `""` = start-up disk); native form
///   `/Volumes/STICK/Music/a.mp3`.
/// - Linux: `volume` is the mount point (`/media/dj/STICK`, `""` = `/`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct TargetPath {
    pub os: TargetOs,
    pub volume: String,
    pub dirs: Vec<String>,
    pub file: String,
}

impl TargetPath {
    pub fn new(os: TargetOs, volume: impl Into<String>, dirs: Vec<String>, file: String) -> Self {
        Self {
            os,
            volume: volume.into(),
            dirs,
            file,
        }
    }

    /// Interprets an absolute path (either slash style) for `os`.
    ///
    /// Returns `None` when the path cannot exist on that OS (e.g. `/home/…` on Windows,
    /// `C:\…` on macOS) or is not absolute.
    pub fn parse(os: TargetOs, path: &str) -> Option<Self> {
        let p = path.replace('\\', "/");
        let b = p.as_bytes();
        let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/';
        let (volume, rest) = match os {
            TargetOs::Windows if drive => (p[..2].to_ascii_uppercase(), &p[3..]),
            TargetOs::Windows => return None,
            _ if !p.starts_with('/') => return None,
            TargetOs::MacOs => match p.strip_prefix("/Volumes/") {
                Some(r) => {
                    let (v, rest) = r.split_once('/')?;
                    (v.to_string(), rest)
                }
                None => (String::new(), &p[1..]),
            },
            TargetOs::Linux => (String::new(), &p[1..]),
        };
        let mut parts: Vec<String> = rest
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .map(str::to_string)
            .collect();
        let file = parts.pop()?;
        Some(Self::new(os, volume, parts, file))
    }

    /// Path in the target OS's own notation.
    pub fn native(&self) -> String {
        let sep = if self.os == TargetOs::Windows {
            "\\"
        } else {
            "/"
        };
        let mut s = self.root();
        for d in &self.dirs {
            s.push_str(d);
            s.push_str(sep);
        }
        s.push_str(&self.file);
        s
    }

    /// Path with forward slashes (`E:/Music/a.mp3`, `/Volumes/STICK/Music/a.mp3`).
    pub fn slashed(&self) -> String {
        self.native().replace('\\', "/")
    }

    /// Root including trailing separator: `E:\`, `/Volumes/STICK/`, `/media/dj/STICK/`, `/`.
    fn root(&self) -> String {
        match self.os {
            TargetOs::Windows => format!("{}\\", self.volume),
            TargetOs::MacOs if self.volume.is_empty() => "/".into(),
            TargetOs::MacOs => format!("/Volumes/{}/", self.volume),
            TargetOs::Linux => format!("{}/", self.volume.trim_end_matches('/')),
        }
    }

    /// `file://localhost/…` URL as used by Rekordbox (percent-encoded).
    pub fn file_url(&self) -> String {
        let slashed = self.slashed();
        let path = slashed.strip_prefix('/').unwrap_or(&slashed);
        let enc = percent_encoding::utf8_percent_encode(path, URL_PATH);
        format!("file://localhost/{enc}")
    }

    /// Path of `self` relative to the directory `base` (same OS), or `None` if they are on
    /// different volumes.
    pub fn relative_to(&self, base_volume: &str, base_dirs: &[String]) -> Option<String> {
        let same = match self.os {
            // Drive letters and macOS volume names are case-insensitive.
            TargetOs::Windows | TargetOs::MacOs => self.volume.eq_ignore_ascii_case(base_volume),
            TargetOs::Linux => {
                self.volume.trim_end_matches('/') == base_volume.trim_end_matches('/')
            }
        };
        if !same {
            return None;
        }
        let common = self
            .dirs
            .iter()
            .zip(base_dirs)
            .take_while(|(a, b)| a == b)
            .count();
        let sep = if self.os == TargetOs::Windows {
            "\\"
        } else {
            "/"
        };
        let mut parts: Vec<&str> = vec![".."; base_dirs.len() - common];
        parts.extend(self.dirs[common..].iter().map(String::as_str));
        parts.push(&self.file);
        Some(parts.join(sep))
    }
}

/// Characters percent-encoded in Rekordbox `Location` URLs (everything except unreserved
/// characters, `/`, `:` and a few sub-delimiters Rekordbox writes literally).
const URL_PATH: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b':')
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'!')
    .remove(b'$')
    .remove(b'&')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(b'+')
    .remove(b',')
    .remove(b';')
    .remove(b'=')
    .remove(b'@');

/// Maximum length (in characters) of a sanitised path component.
const MAX_COMPONENT: usize = 120;

/// Makes `name` safe as a file or folder name on FAT32/exFAT/NTFS and every desktop OS.
///
/// Replaces `<>:"/\|?*` and control characters with `_`, trims trailing dots/spaces, avoids
/// reserved Windows names (`CON`, `NUL`, `COM1`, …) and limits the length (keeping the
/// extension).
pub fn sanitize_component(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    if s.chars().count() > MAX_COMPONENT {
        let (stem, ext) = match s.rfind('.') {
            Some(i) if s.len() - i <= 6 && i > 0 => (&s[..i], &s[i..]),
            _ => (s.as_str(), ""),
        };
        let keep = MAX_COMPONENT.saturating_sub(ext.chars().count());
        let stem: String = stem.chars().take(keep).collect();
        s = format!("{}{ext}", stem.trim_end_matches(['.', ' ']));
    }
    if s.is_empty() {
        return "_".into();
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        s.insert(0, '_');
    }
    s
}

/// `name (2).ext`, `name (3).ext`, …
pub(crate) fn numbered(file: &str, n: usize) -> String {
    match file.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &file[..i], &file[i..]),
        _ => format!("{file} ({n})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paths_per_os() {
        let w = TargetPath::parse(TargetOs::Windows, "e:\\Music\\A\\x.mp3").unwrap();
        assert_eq!((w.volume.as_str(), w.dirs.len()), ("E:", 2));
        assert_eq!(w.native(), "E:\\Music\\A\\x.mp3");
        assert_eq!(w.slashed(), "E:/Music/A/x.mp3");
        assert!(TargetPath::parse(TargetOs::Windows, "/home/dj/x.mp3").is_none());

        let m = TargetPath::parse(TargetOs::MacOs, "/Volumes/STICK/Music/x.mp3").unwrap();
        assert_eq!(
            (m.volume.as_str(), m.dirs.as_slice()),
            ("STICK", &["Music".to_string()][..])
        );
        assert_eq!(m.native(), "/Volumes/STICK/Music/x.mp3");
        let home = TargetPath::parse(TargetOs::MacOs, "/Users/dj/x.mp3").unwrap();
        assert_eq!(home.volume, "");
        assert_eq!(home.native(), "/Users/dj/x.mp3");
        assert!(TargetPath::parse(TargetOs::MacOs, "C:/x.mp3").is_none());

        let l = TargetPath::new(
            TargetOs::Linux,
            "/media/dj/STICK/",
            vec!["Music".into()],
            "x.mp3".into(),
        );
        assert_eq!(l.native(), "/media/dj/STICK/Music/x.mp3");
    }

    #[test]
    fn file_urls_and_relative_paths() {
        let w = TargetPath::parse(TargetOs::Windows, "E:/Music/A B/Mac #ä.mp3").unwrap();
        assert_eq!(
            w.file_url(),
            "file://localhost/E:/Music/A%20B/Mac%20%23%C3%A4.mp3"
        );
        let m = TargetPath::parse(TargetOs::MacOs, "/Volumes/STICK/a&b.mp3").unwrap();
        assert_eq!(m.file_url(), "file://localhost/Volumes/STICK/a&b.mp3");

        let base = ["OpenCrate".to_string(), "Playlists".to_string()];
        assert_eq!(
            w.relative_to("e:", &base).unwrap(),
            "..\\..\\Music\\A B\\Mac #ä.mp3"
        );
        assert_eq!(w.relative_to("F:", &base), None);
    }

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize_component("AC/DC: Live?"), "AC_DC_ Live_");
        assert_eq!(sanitize_component("  dots... "), "dots");
        assert_eq!(sanitize_component("con.mp3"), "_con.mp3");
        assert_eq!(sanitize_component("COM1"), "_COM1");
        assert_eq!(sanitize_component("COMPANY"), "COMPANY");
        assert_eq!(sanitize_component(""), "_");
        let long = format!("{}.flac", "x".repeat(300));
        let s = sanitize_component(&long);
        assert_eq!(s.chars().count(), MAX_COMPONENT);
        assert!(s.ends_with(".flac"));
        assert_eq!(numbered("a.mp3", 2), "a (2).mp3");
        assert_eq!(numbered("noext", 3), "noext (3)");
    }
}
