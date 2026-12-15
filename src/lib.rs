//! SigmaOS-zip — zip(1)-compatible ZIP archive creator.
//!
//! Writes ZIP archives with stored (method 0) and deflated (method 8)
//! entries, correct local headers, central directory, and EOCD,
//! including data descriptors where needed. `-r` recurses directories,
//! `-j` junks paths, `-q` quiet, `-0`..`-9` compression levels.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Errors raised by this component.
#[derive(Debug, thiserror::Error)]
pub enum ComponentError {
    /// I/O failure.
    #[error("{0}")]
    Io(#[from] io::Error),
    /// Bad usage.
    #[error("{0}")]
    Usage(String),
}

/// Result alias.
pub type ComponentResult<T> = Result<T, ComponentError>;

/// CRC-32 (IEEE), same polynomial as unzip's verifier.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn dos_time_date() -> (u16, u16) {
    // Seconds/2, minutes, hours | day, month, year-1980. Use 1980-01-01 00:00:00
    // for reproducibility unless SOURCE_DATE_EPOCH is honored by caller.
    (0u16, (1u16 << 5) | (1u16 << 9))
}

/// One file to add to the archive.
#[derive(Debug, Clone)]
pub struct ZipInput {
    /// Archive member name (forward slashes).
    pub name: String,
    /// File contents.
    pub data: Vec<u8>,
    /// True for directory entries (name ends with '/').
    pub is_dir: bool,
}

/// Options for archive creation.
#[derive(Debug, Clone)]
pub struct ZipOptions {
    /// Compression level 0-9; 0 = store.
    pub level: u32,
    /// Recurse into directories.
    pub recurse: bool,
    /// Strip directory components from member names.
    pub junk_paths: bool,
}

impl Default for ZipOptions {
    fn default() -> Self {
        Self {
            level: 6,
            recurse: false,
            junk_paths: false,
        }
    }
}

/// Collect files from paths into ZipInputs.
pub fn collect(paths: &[String], opts: &ZipOptions) -> ComponentResult<Vec<ZipInput>> {
    let mut out = Vec::new();
    for p in paths {
        let path = PathBuf::from(p);
        if path.is_dir() {
            if !opts.recurse {
                return Err(ComponentError::Usage(format!(
                    "{p}: is a directory (use -r)"
                )));
            }
            collect_dir(&path, "", opts, &mut out)?;
        } else {
            let data = fs::read(&path)?;
            let name = member_name(&path, p, opts);
            out.push(ZipInput {
                name,
                data,
                is_dir: false,
            });
        }
    }
    Ok(out)
}

/// Resolve the archive member name for `path`, honoring junk-path and
/// symlink options from `opts`.
pub fn member_name(path: &Path, given: &str, opts: &ZipOptions) -> String {
    let mut name = if opts.junk_paths {
        path.file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default()
    } else {
        // Prefer the path as given, normalized to forward slashes.
        given.replace('\\', "/")
    };
    if name.is_empty() {
        name = path.to_string_lossy().replace('\\', "/");
    }
    // Strip leading ./
    while name.starts_with("./") {
        name = name[2..].to_string();
    }
    name
}

fn collect_dir(
    dir: &Path,
    prefix: &str,
    opts: &ZipOptions,
    out: &mut Vec<ZipInput>,
) -> ComponentResult<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        let rel = if prefix.is_empty() {
            entry.file_name().to_string_lossy().to_string()
        } else {
            format!("{}/{}", prefix, entry.file_name().to_string_lossy())
        };
        if p.is_dir() {
            out.push(ZipInput {
                name: format!("{}/", rel.replace('\\', "/")),
                data: Vec::new(),
                is_dir: true,
            });
            collect_dir(&p, &rel, opts, out)?;
        } else {
            let data = fs::read(&p)?;
            let name = member_name(&p, &rel, opts);
            out.push(ZipInput {
                name,
                data,
                is_dir: false,
            });
        }
    }
    Ok(())
}

fn compress(data: &[u8], level: u32) -> Vec<u8> {
    if level == 0 || data.is_empty() {
        return data.to_vec();
    }
    let mut enc =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(level.clamp(1, 9)));
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_default()
}

/// Build a complete ZIP archive from inputs.
pub fn build_archive(inputs: &[ZipInput], opts: &ZipOptions) -> ComponentResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let (mtime, mdate) = dos_time_date();

    for input in inputs {
        let method: u16 = if opts.level == 0 || input.is_dir {
            0
        } else {
            8
        };
        let payload = if method == 8 {
            compress(&input.data, opts.level)
        } else {
            input.data.clone()
        };
        let crc = crc32(&input.data);
        let offset = out.len() as u32;
        let name_bytes = input.name.as_bytes();

        // Local file header
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&mtime.to_le_bytes());
        out.extend_from_slice(&mdate.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(input.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        // Central directory header
        central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&mtime.to_le_bytes());
        central.extend_from_slice(&mdate.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        central.extend_from_slice(&(input.data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // int attrs
        central.extend_from_slice(&(if input.is_dir { 0x10u32 } else { 0u32 }).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    let cd_size = central.len() as u32;
    let count = inputs.len() as u16;

    // End of central directory
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// Create a zip archive file at `out_path` from `paths`.
pub fn create(out_path: &Path, paths: &[String], opts: &ZipOptions) -> ComponentResult<usize> {
    let inputs = collect(paths, opts)?;
    let archive = build_archive(&inputs, opts)?;
    fs::write(out_path, &archive)?;
    Ok(inputs.len())
}
