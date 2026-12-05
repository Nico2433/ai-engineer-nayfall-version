//! A small zip reader (stored and deflated entries) for the harness: the `info.json` of other mods' zips, and the checks of the
//! embedded mod zip. It reads the central directory only and the entries asked for, so a 244 MB mod zip is never loaded whole.
use std::io::{Read, Seek, SeekFrom};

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

/// The bytes of one entry.
pub fn read<R: Read + Seek>(r: &mut R, e: &Entry) -> Result<Vec<u8>, String> {
    r.seek(SeekFrom::Start(e.offset))
        .map_err(|e| e.to_string())?;
    let mut head = [0u8; 30];
    r.read_exact(&mut head).map_err(|e| e.to_string())?;
    if u32_at(&head, 0) != 0x0403_4b50 {
        return Err(format!("{}: bad local header", e.name));
    }
    let skip = u16_at(&head, 26) as i64 + u16_at(&head, 28) as i64;
    r.seek(SeekFrom::Current(skip)).map_err(|e| e.to_string())?;
    let mut raw = vec![0u8; e.compressed as usize];
    r.read_exact(&mut raw).map_err(|e| e.to_string())?;
    match e.method {
        0 => Ok(raw),
        8 => {
            let mut out = Vec::with_capacity(e.size as usize);
            flate2::read::DeflateDecoder::new(&raw[..])
                .read_to_end(&mut out)
                .map_err(|x| format!("{}: {x}", e.name))?;
            Ok(out)
        }
        m => Err(format!("{}: unsupported compression method {m}", e.name)),
    }
}

/// `<top folder>/info.json` of a mod zip, parsed.
pub fn info_json<R: Read + Seek>(r: &mut R) -> Result<serde_json::Value, String> {
    let all = entries(r)?;
    let e = all
        .iter()
        .find(|e| e.name.ends_with("/info.json") && e.name.matches('/').count() == 1)
        .ok_or("no <folder>/info.json in the zip")?;
    serde_json::from_slice(&read(r, e)?).map_err(|e| format!("info.json: {e}"))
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
        assert_eq!(read(&mut c, &all[1]).unwrap(), b"return 1");
        assert_eq!(info_json(&mut c).unwrap()["version"], "1.0.0");
    }
}
