//! Minimal ZIP extractor (stored + deflate), for native libraries and the modpack bundle.
use flate2::read::DeflateDecoder;
use std::fs;
use std::io::Read;
use std::path::{Component, Path};

fn u16le(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize)
}
fn u32le(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

fn bad(zip: &Path) -> std::io::Error {
    std::io::Error::other(format!("Archive ZIP invalide: {}", zip.display()))
}

/// Lists entry names, then extracts those that `keep` accepts (path traversal entries are skipped).
pub fn extract(zip_file: &Path, dest: &Path, keep: &dyn Fn(&str) -> bool) -> std::io::Result<usize> {
    let buf = fs::read(zip_file)?;
    if buf.len() < 22 {
        return Err(bad(zip_file));
    }
    // Find the "end of central directory" record by scanning backwards.
    let mut eocd = buf.len() - 22;
    loop {
        if u32le(&buf, eocd) == Some(0x0605_4b50) {
            break;
        }
        if eocd == 0 {
            return Err(bad(zip_file));
        }
        eocd -= 1;
    }
    let count = u16le(&buf, eocd + 10).ok_or_else(|| bad(zip_file))?;
    let mut ptr = u32le(&buf, eocd + 16).ok_or_else(|| bad(zip_file))?;
    let mut written = 0;
    for _ in 0..count {
        let e = || bad(zip_file);
        if u32le(&buf, ptr) != Some(0x0201_4b50) {
            return Err(e());
        }
        let method = u16le(&buf, ptr + 10).ok_or_else(e)?;
        let csize = u32le(&buf, ptr + 20).ok_or_else(e)?;
        let name_len = u16le(&buf, ptr + 28).ok_or_else(e)?;
        let extra_len = u16le(&buf, ptr + 30).ok_or_else(e)?;
        let comment_len = u16le(&buf, ptr + 32).ok_or_else(e)?;
        let local = u32le(&buf, ptr + 42).ok_or_else(e)?;
        let name = String::from_utf8_lossy(buf.get(ptr + 46..ptr + 46 + name_len).ok_or_else(e)?).replace('\\', "/");
        ptr += 46 + name_len + extra_len + comment_len;

        if name.ends_with('/') || !keep(&name) {
            continue;
        }
        let rel = Path::new(&name);
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            continue; // ignore path traversal and absolute entries
        }
        let start = local + 30 + u16le(&buf, local + 26).ok_or_else(e)? + u16le(&buf, local + 28).ok_or_else(e)?;
        let data = buf.get(start..start + csize).ok_or_else(e)?;
        let target = dest.join(rel);
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir)?;
        }
        match method {
            0 => fs::write(&target, data)?,
            8 => {
                let mut out = Vec::new();
                DeflateDecoder::new(data).read_to_end(&mut out)?;
                fs::write(&target, out)?;
            }
            m => return Err(std::io::Error::other(format!("Compression ZIP non supportée ({m}) dans {}", zip_file.display()))),
        }
        written += 1;
    }
    Ok(written)
}
