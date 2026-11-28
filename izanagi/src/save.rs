//! Save and load.
//!
//! A tiny versioned binary format for game saves. Four-byte magic,
//! two-byte version, four-byte length, then bytes. No serde dependency —
//! users serialize their own structs into the byte buffer however they
//! like (bincode, postcard, hand-rolled).
//!
//! ```no_run
//! use izanagi::save::Save;
//!
//! let data: Vec<u8> = b"level=3;coins=42".to_vec();
//! Save::write("save.dat", 1, &data).unwrap();
//! let (version, bytes) = Save::read("save.dat").unwrap();
//! ```

use crate::error::{Error, Result};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const MAGIC: [u8; 4] = *b"IZAN";
const TEMP_WRITE_ATTEMPTS: usize = 1024;

fn temporary_save_path(path: &Path, attempt: usize) -> PathBuf {
    let mut candidate = path.as_os_str().to_os_string();
    if attempt == 0 {
        candidate.push(".tmp");
    } else {
        candidate.push(format!(".tmp{attempt}"));
    }
    PathBuf::from(candidate)
}

fn write_temp_file(
    path: &Path,
    bytes: &[u8],
    permissions: Option<&fs::Permissions>,
) -> Result<PathBuf> {
    for attempt in 0..TEMP_WRITE_ATTEMPTS {
        let temp = temporary_save_path(path, attempt);
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        };
        let mut write_result = match permissions {
            Some(permissions) => fs::set_permissions(&temp, permissions.clone()),
            None => Ok(()),
        };
        if write_result.is_ok() {
            write_result = file.write_all(bytes);
        }
        if write_result.is_ok() {
            write_result = file.sync_all();
        }
        drop(file);
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temp);
            return Err(error.into());
        }
        return Ok(temp);
    }
    Err(Error::Io(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!("could not allocate a temporary save path after {TEMP_WRITE_ATTEMPTS} attempts"),
    )))
}

/// Simple versioned save file.
pub struct Save;

impl Save {
    /// Write a save at `path` with an explicit schema `version`.
    ///
    /// The payload is written to a temporary sibling and renamed over `path`;
    /// a failure before the rename leaves the previous save untouched. An
    /// existing save's permissions are carried to its replacement.
    pub fn write(path: impl AsRef<Path>, version: u16, data: &[u8]) -> Result<()> {
        let path = path.as_ref();
        let existing_permissions = match fs::metadata(path) {
            Ok(metadata) => Some(metadata.permissions()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        // Delegates to `encode` so the wire layout exists in exactly one
        // place — the byte-pinned test covers files and memory identically.
        let bytes = Self::encode(version, data);
        let temp = write_temp_file(path, &bytes, existing_permissions.as_ref())?;
        if let Err(error) = fs::rename(&temp, path) {
            let _ = fs::remove_file(&temp);
            return Err(error.into());
        }
        Ok(())
    }

    /// Read a save. Returns `(version, data)`.
    pub fn read(path: impl AsRef<Path>) -> Result<(u16, Vec<u8>)> {
        let bytes = fs::read(path)?;
        Self::parse(&bytes)
    }

    /// Parse an in-memory save buffer (useful for tests and embedded assets).
    pub fn parse(bytes: &[u8]) -> Result<(u16, Vec<u8>)> {
        if bytes.len() < 10 {
            return Err(Error::Config(format!("save too short: {} bytes", bytes.len())));
        }
        if bytes[0..4] != MAGIC {
            return Err(Error::Config("not an IZANAGI save (bad magic)".into()));
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        let len = u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]) as usize;
        // Subtraction, not `10 + len`: on 32-bit targets a hostile header
        // declaring `u32::MAX` bytes wraps the addition below the guard and
        // panics on the slice — same fix as izanagi_kit's savefile parser.
        if len > bytes.len() - 10 {
            return Err(Error::Config(format!(
                "save truncated: header claims {len} bytes, have {}",
                bytes.len() - 10
            )));
        }
        Ok((version, bytes[10..10 + len].to_vec()))
    }

    /// Encode to an in-memory buffer (no I/O).
    pub fn encode(version: u16, data: &[u8]) -> Vec<u8> {
        let mut buf = Vec::with_capacity(10 + data.len());
        buf.extend_from_slice(&MAGIC);
        buf.extend_from_slice(&version.to_le_bytes());
        buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
        buf.extend_from_slice(data);
        buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_in_memory() {
        let payload = b"hello world";
        let enc = Save::encode(7, payload);
        let (v, d) = Save::parse(&enc).unwrap();
        assert_eq!(v, 7);
        assert_eq!(d, payload);
    }

    #[test]
    fn rejects_bad_magic() {
        let bytes = b"XXXX\x00\x00\x00\x00\x00\x00";
        assert!(Save::parse(bytes).is_err());
    }

    #[test]
    fn parse_never_panics_on_any_truncation_or_single_byte_corruption() {
        let full = Save::encode(3, b"payload bytes here");
        for n in 0..=full.len() {
            let _ = Save::parse(&full[..n]);
        }
        for i in 0..full.len() {
            let mut d = full.clone();
            d[i] ^= 0xFF;
            let _ = Save::parse(&d);
        }
        let mut g = vec![0xAAu8; 96];
        for seed in 0..512u32 {
            for (i, b) in g.iter_mut().enumerate() {
                *b = seed.wrapping_mul(31).wrapping_add(i as u32) as u8;
            }
            let _ = Save::parse(&g);
        }
    }

    #[test]
    fn rejects_hostile_declared_len() {
        // A header declaring u32::MAX payload bytes: on 32-bit `usize` the
        // old `10 + len` comparison overflowed and let the slice panic.
        // The subtraction form cannot wrap.
        let mut enc = Save::encode(1, b"x");
        enc[6..10].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Save::parse(&enc).is_err());
    }

    #[test]
    fn rejects_truncated() {
        let mut enc = Save::encode(1, b"abcd");
        enc.pop();
        assert!(Save::parse(&enc).is_err());
    }

    #[test]
    fn empty_payload_roundtrip() {
        let enc = Save::encode(0, &[]);
        let (v, d) = Save::parse(&enc).unwrap();
        assert_eq!(v, 0);
        assert!(d.is_empty());
    }

    #[test]
    fn format_layout_is_byte_exact() {
        // Roundtrip tests cannot see a self-consistent format change — a
        // u64 length or a BE version keeps its own tests green while every
        // save file in the wild goes unreadable. The wire contract is
        // pinned: MAGIC(4) + version(u16 LE) + len(u32 LE) + payload.
        let enc = Save::encode(0x0102, b"AB");
        assert_eq!(
            enc,
            b"IZAN\x02\x01\x02\x00\x00\x00AB".to_vec(),
            "save layout drifted — old saves can no longer be read"
        );
        let (v, d) = Save::parse(&enc).unwrap();
        assert_eq!(v, 0x0102);
        assert_eq!(d, b"AB");
    }

    #[test]
    fn write_replaces_instead_of_mutating_the_existing_save() {
        let dir =
            std::env::temp_dir().join(format!("izanagi_save_replace_probe_{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("save.dat");
        let shadow = dir.join("shadow.dat");
        Save::write(&path, 1, b"old").unwrap();
        std::fs::hard_link(&path, &shadow).unwrap();
        Save::write(&path, 2, b"new").unwrap();
        assert_eq!(std::fs::read(&shadow).unwrap(), Save::encode(1, b"old"));
        assert_eq!(std::fs::read(&path).unwrap(), Save::encode(2, b"new"));
        let entries = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(entries, 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_replacement_removes_the_temporary_file() {
        let dir = std::env::temp_dir()
            .join(format!("izanagi_save_failed_replace_probe_{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let target = dir.join("save.dat");
        std::fs::create_dir(&target).unwrap();
        assert!(Save::write(&target, 1, b"new").is_err());
        let entries = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(entries, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_and_encode_emit_the_same_bytes() {
        // `write` delegates to `encode`; this guards the delegation itself —
        // a second layout in `write` would break files while the pinned
        // in-memory bytes stayed green.
        let dir = std::env::temp_dir().join("izanagi_save_layout_probe.dat");
        Save::write(&dir, 0xBEEF, b"xy").unwrap();
        let on_disk = std::fs::read(&dir).unwrap();
        let _ = std::fs::remove_file(&dir);
        assert_eq!(on_disk, Save::encode(0xBEEF, b"xy"));
    }
}
