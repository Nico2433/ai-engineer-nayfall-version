//! A small zip reader (stored and deflated entries) for the harness: the `info.json` of other mods' zips, and the checks of the
//! embedded mod zip. It reads the central directory only and the entries asked for, so a 244 MB mod zip is never loaded whole.
use std::io::{Read, Seek, SeekFrom};

/// Bounds on what an archive may make the reader allocate or inflate (the lengths in a zip are the archive's claim, not a fact).
const MAX_DIRECTORY: u64 = 16 << 20;
/// An `info.json` is a few kilobytes.
pub const MAX_INFO: u64 = 1 << 20;
/// The largest member the harness reads whole (the mod's own files are far smaller).
pub const MAX_MEMBER: u64 = 64 << 20;

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    method: u16,
    compressed: u64,
    pub size: u64,
    offset: u64,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// The entries of the zip behind `r` (files and folders, in the central directory's order).
pub fn entries<R: Read + Seek>(r: &mut R) -> Result<Vec<Entry>, String> {
    let len = r.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    // The end-of-central-directory record is in the last 64 KiB + 22 bytes (a comment may follow it).
    let tail_len = len.min(65_557);
    r.seek(SeekFrom::Start(len - tail_len))
        .map_err(|e| e.to_string())?;
    let mut tail = vec![0u8; tail_len as usize];
    r.read_exact(&mut tail).map_err(|e| e.to_string())?;
    let eocd = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| tail[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or("not a zip: no end-of-central-directory record")?;
    let count = u16_at(&tail, eocd + 10) as usize;
    let size = u32_at(&tail, eocd + 12) as u64;
    let start = u32_at(&tail, eocd + 16) as u64;
    if start == 0xFFFF_FFFF || count == 0xFFFF {
        return Err("zip64 isn't supported".into());
    }
    if size > MAX_DIRECTORY || start.checked_add(size).is_none_or(|end| end > len) {
        return Err(format!(
            "the central directory ({size} bytes at {start}) doesn't fit the file ({len} bytes)"
        ));
    }
    r.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut dir = vec![0u8; size as usize];
    r.read_exact(&mut dir).map_err(|e| e.to_string())?;
    let mut out = vec![];
    let mut at = 0;
    for _ in 0..count {
        if dir.get(at..at + 46).is_none() || u32_at(&dir, at) != 0x0201_4b50 {
            return Err("bad central directory".into());
        }
        let (n, m, c) = (
            u16_at(&dir, at + 28) as usize,
            u16_at(&dir, at + 30) as usize,
            u16_at(&dir, at + 32) as usize,
        );
        let name =
            String::from_utf8_lossy(dir.get(at + 46..at + 46 + n).ok_or("bad name")?).into_owned();
        if let Some(why) = unsafe_name(&name) {
            return Err(format!("unsafe entry name {name:?}: {why}"));
        }
        out.push(Entry {
            name,
            method: u16_at(&dir, at + 10),
            compressed: u32_at(&dir, at + 20) as u64,
            size: u32_at(&dir, at + 24) as u64,
            offset: u32_at(&dir, at + 42) as u64,
        });
        at += 46 + n + m + c;
    }
    Ok(out)
}

/// Why an entry name must never be used as a path (zip-slip): absolute, a drive, or a `..` component, with `/` or `\\` as separators.
/// The reader itself never writes to disk; the names are refused at the directory so that nothing built on them can.
fn unsafe_name(name: &str) -> Option<&'static str> {
    if name.contains('\0') {
        return Some("a NUL");
    }
    if name.starts_with('/') || name.starts_with('\\') {
        return Some("absolute");
    }
    let b = name.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return Some("a drive");
    }
    if name.split(['/', '\\']).any(|c| c == "..") {
        return Some("a `..` component");
    }
    None
}

/// The bytes of one entry, at most `max` of them: the compressed length must lie inside the file, the inflated one is cut off at
/// `max` (an error, not a truncation) and must be the length the directory declares.
pub fn read<R: Read + Seek>(r: &mut R, e: &Entry, max: u64) -> Result<Vec<u8>, String> {
    if e.size > max || e.compressed > max.max(e.size) + (max >> 3) + 1024 {
        return Err(format!(
            "{}: {} bytes is over the {max} allowed",
            e.name, e.size
        ));
    }
    let len = r.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    r.seek(SeekFrom::Start(e.offset))
        .map_err(|e| e.to_string())?;
    let mut head = [0u8; 30];
    r.read_exact(&mut head).map_err(|e| e.to_string())?;
    if u32_at(&head, 0) != 0x0403_4b50 {
        return Err(format!("{}: bad local header", e.name));
    }
    let skip = u16_at(&head, 26) as u64 + u16_at(&head, 28) as u64;
    let data = e.offset + 30 + skip;
    if data.checked_add(e.compressed).is_none_or(|end| end > len) {
        return Err(format!(
            "{}: its data runs past the end of the file",
            e.name
        ));
    }
    r.seek(SeekFrom::Start(data)).map_err(|e| e.to_string())?;
    let mut raw = vec![0u8; e.compressed as usize];
    r.read_exact(&mut raw).map_err(|e| e.to_string())?;
    let out = match e.method {
        0 => raw,
        8 => {
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(&raw[..])
                .take(max + 1)
                .read_to_end(&mut out)
                .map_err(|x| format!("{}: {x}", e.name))?;
            out
        }
        m => return Err(format!("{}: unsupported compression method {m}", e.name)),
    };
    if out.len() as u64 > max {
        return Err(format!("{}: inflates past the {max} allowed", e.name));
    }
    if out.len() as u64 != e.size {
        return Err(format!(
            "{}: {} bytes where the directory says {}",
            e.name,
            out.len(),
            e.size
        ));
    }
    Ok(out)
}

/// `<top folder>/info.json` of a mod zip, parsed.
pub fn info_json<R: Read + Seek>(r: &mut R) -> Result<serde_json::Value, String> {
    let all = entries(r)?;
    let e = all
        .iter()
        .find(|e| e.name.ends_with("/info.json") && e.name.matches('/').count() == 1)
        .ok_or("no <folder>/info.json in the zip")?;
    serde_json::from_slice(&read(r, e, MAX_INFO)?).map_err(|e| format!("info.json: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_what_the_core_zip_writer_wrote() {
        let files = vec![
            (
                "m_1.0.0/info.json".to_string(),
                br#"{"name":"m","version":"1.0.0"}"#.to_vec(),
            ),
            ("m_1.0.0/x.lua".to_string(), b"return 1".to_vec()),
        ];
        let zip = engineer_core::zipwrite::zip_stored(&files);
        let mut c = Cursor::new(zip);
        let all = entries(&mut c).unwrap();
        assert_eq!(
            all.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["m_1.0.0/info.json", "m_1.0.0/x.lua"]
        );
        assert_eq!(read(&mut c, &all[1], MAX_MEMBER).unwrap(), b"return 1");
        assert_eq!(info_json(&mut c).unwrap()["version"], "1.0.0");
    }

    /// Zip-slip: a name that climbs out of its folder or is absolute is refused when the directory is read, so no caller can write it.
    #[test]
    fn entry_names_that_escape_are_refused() {
        for bad in [
            "../evil.lua",
            "m_1.0.0/../../evil.lua",
            "/etc/passwd",
            "C:/Windows/x",
            "..\\evil.lua",
            "\\abs.lua",
            "m/..",
        ] {
            let zip = engineer_core::zipwrite::zip_stored(&[(bad.to_string(), b"x".to_vec())]);
            let err = entries(&mut Cursor::new(zip)).unwrap_err();
            assert!(err.contains("unsafe entry name"), "{bad}: {err}");
        }
        let ok =
            engineer_core::zipwrite::zip_stored(&[("m_1.0.0/a..b.lua".to_string(), b"x".to_vec())]);
        assert!(entries(&mut Cursor::new(ok)).is_ok());
    }

    /// A zip whose directory lies about a member's sizes, or about where the directory is.
    fn tampered(change: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
        let mut z = engineer_core::zipwrite::zip_stored(&[(
            "m_1.0.0/info.json".to_string(),
            br#"{"version":"1.0.0"}"#.to_vec(),
        )]);
        change(&mut z);
        z
    }

    #[test]
    fn an_archive_cannot_make_the_reader_allocate_or_read_what_it_claims() {
        let at = |z: &[u8], sig: [u8; 4]| z.windows(4).position(|w| w == sig).unwrap();
        // The uncompressed size in the directory says 2 GB.
        let z = tampered(|z| {
            let c = at(z, [0x50, 0x4b, 0x01, 0x02]);
            z[c + 24..c + 28].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        });
        let mut c = Cursor::new(z);
        let e = entries(&mut c).unwrap();
        assert!(
            read(&mut c, &e[0], MAX_INFO)
                .unwrap_err()
                .contains("allowed")
        );
        // A size that disagrees with the data is an error too.
        let z = tampered(|z| {
            let c = at(z, [0x50, 0x4b, 0x01, 0x02]);
            z[c + 24..c + 28].copy_from_slice(&5u32.to_le_bytes());
        });
        let mut c = Cursor::new(z);
        let e = entries(&mut c).unwrap();
        assert!(
            read(&mut c, &e[0], MAX_INFO)
                .unwrap_err()
                .contains("where the directory says")
        );
        // A compressed length running past the end of the file.
        let z = tampered(|z| {
            let c = at(z, [0x50, 0x4b, 0x01, 0x02]);
            z[c + 20..c + 24].copy_from_slice(&900_000u32.to_le_bytes());
        });
        let mut c = Cursor::new(z);
        let e = entries(&mut c).unwrap();
        assert!(read(&mut c, &e[0], MAX_INFO).is_err());
        // A central directory claiming more bytes than the file has.
        let z = tampered(|z| {
            let eo = at(z, [0x50, 0x4b, 0x05, 0x06]);
            z[eo + 12..eo + 16].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
        });
        assert!(
            entries(&mut Cursor::new(z))
                .unwrap_err()
                .contains("doesn't fit")
        );
    }

    #[test]
    fn a_deflated_member_that_inflates_past_its_cap_is_refused_not_truncated() {
        use std::io::Write;
        let big = vec![b'a'; 3 << 20];
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&big).unwrap();
        let packed = enc.finish().unwrap();
        // Hand-built one-member archive: method 8, the directory says 3 MiB.
        let name = b"m/info.json";
        let mut z = vec![];
        z.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        z.extend_from_slice(&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        z.extend_from_slice(&(big.len() as u32).to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&[0, 0]);
        z.extend_from_slice(name);
        z.extend_from_slice(&packed);
        let cd = z.len() as u32;
        z.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        z.extend_from_slice(&[20, 0, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        z.extend_from_slice(&(big.len() as u32).to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&[0u8; 12]);
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(name);
        let size = z.len() as u32 - cd;
        z.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        z.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
        z.extend_from_slice(&size.to_le_bytes());
        z.extend_from_slice(&cd.to_le_bytes());
        z.extend_from_slice(&[0, 0]);
        let mut c = Cursor::new(z);
        let e = entries(&mut c).unwrap();
        assert_eq!(read(&mut c, &e[0], MAX_MEMBER).unwrap().len(), big.len());
        assert!(
            read(&mut c, &e[0], MAX_INFO)
                .unwrap_err()
                .contains("allowed")
        );
        // An entry that declares a small size but inflates past its cap.
        let mut small = e[0].clone();
        small.size = 10;
        assert!(
            read(&mut c, &small, 4096)
                .unwrap_err()
                .contains("inflates past")
        );
    }
}
