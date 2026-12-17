//! Finds music files on shared storage and reads their tags and cover art.
use lofty::{file::{AudioFile, TaggedFileExt}, tag::Accessor};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub no: u32,
    pub secs: f32,
}

const EXT: &[&str] = &["mp3", "m4a", "flac", "wav", "ogg", "opus", "aac"];

pub fn scan() -> Vec<Track> {
    let mut out = Vec::new();
    walk(Path::new("/storage/emulated/0"), 0, &mut out);
    out.sort_by_key(|t| t.title.to_lowercase());
    out
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<Track>) {
    if depth > 8 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || (depth == 0 && name == "Android") {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            walk(&p, depth + 1, out);
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| EXT.contains(&x.to_lowercase().as_str())) {
            out.push(read(&p));
        }
    }
}

fn read(p: &Path) -> Track {
    let stem = p.file_stem().map(|s| s.to_string_lossy().replace('_', " ")).unwrap_or_default();
    let mut t = Track { path: p.to_path_buf(), title: stem, artist: "Unknown artist".into(), album: String::new(), no: 0, secs: 0.0 };
    if let Ok(f) = lofty::read_from_path(p) {
        t.secs = f.properties().duration().as_secs_f32();
        if let Some(tag) = f.primary_tag().or_else(|| f.first_tag()) {
            if let Some(x) = tag.title().filter(|x| !x.trim().is_empty()) {
                t.title = x.to_string();
            }
            if let Some(x) = tag.artist().filter(|x| !x.trim().is_empty()) {
                t.artist = x.to_string();
            }
            if let Some(x) = tag.album() {
                t.album = x.to_string();
            }
            t.no = tag.track().unwrap_or(0);
        }
    }
    t
}

/// Square grayscale cover as RGBA pixels, Mono is black and white.
pub fn cover(p: &Path, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let f = lofty::read_from_path(p).ok()?;
    let tag = f.primary_tag().or_else(|| f.first_tag())?;
    let pic = tag.pictures().first()?;
    let img = image::load_from_memory(pic.data()).ok()?.resize_to_fill(size, size, image::imageops::FilterType::Triangle).grayscale().to_rgba8();
    Some((size, size, img.into_raw()))
}
