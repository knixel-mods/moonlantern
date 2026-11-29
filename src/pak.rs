//! Minimal reader for the game's `.pak` archives (Larian "LSPK", versions 15–18).
//!
//! Only what a mod manager needs: the list of files inside, and the contents of a
//! single small file (the mod's `meta.lsx`).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const SIGNATURE: &[u8; 4] = b"LSPK";

pub struct PakEntry {
    pub name: String,
    offset: u64,
    size_on_disk: u64,
    uncompressed_size: u64,
    flags: u32,
    archive_part: u32,
}

pub struct Pak {
    file: File,
    pub entries: Vec<PakEntry>,
}

fn u16_at(b: &[u8], o: usize) -> u64 {
    u16::from_le_bytes([b[o], b[o + 1]]) as u64
}
fn u32_at(b: &[u8], o: usize) -> u64 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as u64
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

fn entry_name(raw: &[u8]) -> String {
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).replace('\\', "/")
}

impl Pak {
    pub fn open(path: &Path) -> Result<Pak, String> {
        let mut file = File::open(path).map_err(|e| format!("cannot open: {e}"))?;
        let mut head = [0u8; 40];
        let n = file.read(&mut head).map_err(|e| e.to_string())?;
        if n < 38 || &head[0..4] != SIGNATURE {
            return Err("not a game package (.pak) file".into());
        }
        let version = u32_at(&head, 4);
        if !(15..=18).contains(&version) {
            return Err(format!("unsupported package version {version}"));
        }
        let list_offset = u64_at(&head, 8);

        file.seek(SeekFrom::Start(list_offset)).map_err(|e| e.to_string())?;
        let mut counts = [0u8; 8];
        file.read_exact(&mut counts).map_err(|e| format!("file list: {e}"))?;
        let num_files = u32_at(&counts, 0) as usize;
        let compressed_size = u32_at(&counts, 4) as usize;
        if num_files > 1_000_000 || compressed_size > 512 * 1024 * 1024 {
            return Err("file list is implausibly large".into());
        }
        let mut compressed = vec![0u8; compressed_size];
        file.read_exact(&mut compressed).map_err(|e| format!("file list: {e}"))?;

        let entry_size = if version == 18 { 272 } else { 296 };
        let table = lz4_flex::block::decompress(&compressed, num_files * entry_size)
            .map_err(|e| format!("file list is damaged: {e}"))?;
        if table.len() < num_files * entry_size {
            return Err("file list is truncated".into());
        }

        let entries = table
            .chunks_exact(entry_size)
            .map(|e| {
                let name = entry_name(&e[0..256]);
                if version == 18 {
                    PakEntry {
                        name,
                        offset: u32_at(e, 256) | (u16_at(e, 260) << 32),
                        archive_part: e[262] as u32,
                        flags: e[263] as u32,
                        size_on_disk: u32_at(e, 264),
                        uncompressed_size: u32_at(e, 268),
                    }
                } else {
                    PakEntry {
                        name,
                        offset: u64_at(e, 256),
                        size_on_disk: u64_at(e, 264),
                        uncompressed_size: u64_at(e, 272),
                        archive_part: u32_at(e, 280) as u32,
                        flags: u32_at(e, 284) as u32,
                    }
                }
            })
            .collect();
        Ok(Pak { file, entries })
    }

    /// Read one file from the package (only for small files such as `meta.lsx`).
    pub fn read(&mut self, index: usize) -> Result<Vec<u8>, String> {
        let e = &self.entries[index];
        if e.archive_part != 0 {
            return Err("file lives in another part of a split package".into());
        }
        if e.size_on_disk > 64 * 1024 * 1024 || e.uncompressed_size > 64 * 1024 * 1024 {
            return Err("file is too large".into());
        }
        let mut raw = vec![0u8; e.size_on_disk as usize];
        self.file.seek(SeekFrom::Start(e.offset)).map_err(|e| e.to_string())?;
        self.file.read_exact(&mut raw).map_err(|e| e.to_string())?;

        let method = e.flags & 0x0F;
        if method == 0 || e.uncompressed_size == 0 {
            return Ok(raw);
        }
        let size = e.uncompressed_size as usize;
        match method {
            1 => {
                let mut out = Vec::with_capacity(size);
                flate2::read::ZlibDecoder::new(&raw[..])
                    .read_to_end(&mut out)
                    .map_err(|e| format!("zlib: {e}"))?;
                Ok(out)
            }
            2 => lz4_flex::block::decompress(&raw, size).or_else(|_| {
                let mut out = Vec::with_capacity(size);
                lz4_flex::frame::FrameDecoder::new(&raw[..])
                    .read_to_end(&mut out)
                    .map(|_| out)
                    .map_err(|e| format!("lz4: {e}"))
            }),
            m => Err(format!("unsupported compression method {m}")),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Build a version-18 package in memory with LZ4-compressed files (used by tests and the demo).
    pub fn build_pak(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(SIGNATURE);
        out.extend_from_slice(&18u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes()); // list offset, patched below
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&[0u8, 0u8]);
        out.extend_from_slice(&[0u8; 16]);
        out.extend_from_slice(&1u16.to_le_bytes());
        let mut table = Vec::new();
        for (name, data) in files {
            let compressed = lz4_flex::block::compress(data);
            let offset = out.len() as u64;
            out.extend_from_slice(&compressed);
            let mut n = [0u8; 256];
            n[..name.len()].copy_from_slice(name.as_bytes());
            table.extend_from_slice(&n);
            table.extend_from_slice(&(offset as u32).to_le_bytes());
            table.extend_from_slice(&((offset >> 32) as u16).to_le_bytes());
            table.push(0);
            table.push(2);
            table.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            table.extend_from_slice(&(data.len() as u32).to_le_bytes());
        }
        let list_offset = out.len() as u64;
        out[8..16].copy_from_slice(&list_offset.to_le_bytes());
        let ct = lz4_flex::block::compress(&table);
        out.extend_from_slice(&(files.len() as u32).to_le_bytes());
        out.extend_from_slice(&(ct.len() as u32).to_le_bytes());
        out.extend_from_slice(&ct);
        out
    }

    #[test]
    fn reads_back_files() {
        let dir = std::env::temp_dir().join("lantern-pak-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.pak");
        std::fs::write(&path, build_pak(&[("Mods/A/meta.lsx", b"hello meta"), ("x/y.txt", b"zz")]))
            .unwrap();
        let mut pak = Pak::open(&path).unwrap();
        assert_eq!(pak.entries.len(), 2);
        assert_eq!(pak.entries[0].name, "Mods/A/meta.lsx");
        assert_eq!(pak.read(0).unwrap(), b"hello meta");
        assert_eq!(pak.read(1).unwrap(), b"zz");
    }
}
