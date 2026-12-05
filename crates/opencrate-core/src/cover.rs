// SPDX-License-Identifier: GPL-3.0-or-later
//! Album covers: the front cover embedded in a track's tags, else an image file such as
//! `cover.jpg` in its folder, else a cover downloaded from the Cover Art Archive into the cover
//! cache (`covers/` next to the library). Audio files and their folders are never written.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// Folder of downloaded covers; set once the library is opened.
static CACHE: RwLock<Option<PathBuf>> = RwLock::new(None);

/// The cover cache for the library at `library_path`.
pub fn cache_dir_for(library_path: &Path) -> PathBuf {
    library_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("covers")
}

/// Makes [`find`] look into `dir` for downloaded covers.
pub fn set_cache_dir(dir: PathBuf) {
    *CACHE.write().unwrap_or_else(|e| e.into_inner()) = Some(dir);
}

/// Cache file name (without extension) for an audio file: FNV-1a hash of its path.
fn cache_key(audio: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in audio.to_string_lossy().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The downloaded cover of `audio` in `dir`, if there is one.
pub fn cached_file(dir: &Path, audio: &Path) -> Option<PathBuf> {
    let key = cache_key(audio);
    ["jpg", "png", "gif", "webp"]
        .iter()
        .map(|ext| dir.join(format!("{key}.{ext}")))
        .find(|p| p.is_file())
}

/// Stores a downloaded cover for `audio` in `dir`.
pub fn store_cached(dir: &Path, audio: &Path, data: &[u8]) -> crate::Result<PathBuf> {
    let ext = image_extension(data).ok_or_else(|| crate::Error::Invalid("not an image".into()))?;
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.{ext}", cache_key(audio)));
    fs::write(&path, data)?;
    Ok(path)
}

fn cached(audio: &Path) -> Option<Cover> {
    let dir = CACHE.read().unwrap_or_else(|e| e.into_inner()).clone()?;
    let file = cached_file(&dir, audio)?;
    let data = fs::read(&file).ok()?;
    Some(Cover {
        ext: image_extension(&data)?,
        data,
        file: Some(file),
    })
}

/// Image files next to the audio that DJ and music programs use as album cover.
const FOLDER_COVERS: [&str; 6] = ["cover", "folder", "front", "album", "Cover", "Folder"];

/// A track's cover image.
pub struct Cover {
    /// Encoded image (JPEG, PNG, GIF or WebP).
    pub data: Vec<u8>,
    /// File extension matching the data.
    pub ext: &'static str,
    /// The image file in the track's folder, `None` for an embedded cover.
    pub file: Option<PathBuf>,
}

/// The cover of the audio file at `audio`, if it has one.
pub fn find(audio: &Path) -> Option<Cover> {
    own(audio).or_else(|| cached(audio))
}

/// Embedded or folder cover (the ones that come with the music), without the download cache.
pub fn own(audio: &Path) -> Option<Cover> {
    embedded(audio).or_else(|| {
        let file = folder_cover(audio)?;
        let data = fs::read(&file).ok()?;
        Some(Cover {
            ext: image_extension(&data)?,
            data,
            file: Some(file),
        })
    })
}

/// The cover scaled to fit `max_px` × `max_px` (never enlarged), as JPEG.
pub fn thumbnail(audio: &Path, max_px: u32) -> Option<Vec<u8>> {
    let cover = find(audio)?;
    let img = image::load_from_memory(&cover.data).ok()?;
    let img = if img.width() > max_px || img.height() > max_px {
        img.thumbnail(max_px, max_px)
    } else {
        img
    };
    let mut out = Cursor::new(Vec::new());
    // JPEG has no alpha channel.
    image::DynamicImage::ImageRgb8(img.to_rgb8())
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .ok()?;
    Some(out.into_inner())
}

fn embedded(audio: &Path) -> Option<Cover> {
    use lofty::file::TaggedFileExt;
    use lofty::picture::PictureType;
    let opts = lofty::config::ParseOptions::new().read_properties(false);
    let tagged = lofty::probe::Probe::open(audio)
        .ok()?
        .options(opts)
        .read()
        .ok()?;
    let pics: Vec<&lofty::picture::Picture> =
        tagged.tags().iter().flat_map(|t| t.pictures()).collect();
    let pic = pics
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pics.first())?;
    Some(Cover {
        ext: image_extension(pic.data())?,
        data: pic.data().to_vec(),
        file: None,
    })
}

/// File extension for the supported image formats, from the data's magic bytes.
pub fn image_extension(data: &[u8]) -> Option<&'static str> {
    match data {
        [0xFF, 0xD8, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [b'G', b'I', b'F', ..] => Some("gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => None,
    }
}

fn folder_cover(audio: &Path) -> Option<PathBuf> {
    let dir = audio.parent()?;
    for name in FOLDER_COVERS {
        for ext in ["jpg", "jpeg", "png"] {
            let p = dir.join(format!("{name}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn folder_cover_is_found_and_scaled() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("a.mp3");
        fs::write(&audio, b"not audio").unwrap();
        assert!(find(&audio).is_none());
        fs::write(dir.path().join("folder.png"), png(600, 300)).unwrap();
        let c = find(&audio).unwrap();
        assert_eq!(c.ext, "png");
        assert_eq!(
            c.file.as_deref(),
            Some(dir.path().join("folder.png").as_path())
        );
        let thumb = image::load_from_memory(&thumbnail(&audio, 200).unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (200, 100));
        // Small images are not enlarged.
        fs::write(dir.path().join("cover.png"), png(40, 40)).unwrap();
        let thumb = image::load_from_memory(&thumbnail(&audio, 200).unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (40, 40));
    }
}
