//! Takes one named file out of a `.tgz`, without a tar crate.
//!
//! The archive is already hash-checked. This reader still treats it as untrusted: it never
//! uses a member name as a path (the caller picks the output file), it ignores links, and it
//! stops at `max_bytes`.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use flate2::read::GzDecoder;

const BLOCK: usize = 512;
/// Longest long-name record read (GNU `L` or pax `x`).
const MAX_NAME_RECORD: u64 = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum ExtractError {
    NotFound,
    TooLarge,
    Corrupt,
    Io,
}

impl From<io::Error> for ExtractError {
    fn from(_: io::Error) -> Self {
        Self::Corrupt
    }
}

/// Copies the regular file `member` from the archive at `archive` to `dest` (new file).
pub fn extract_member(
    archive: &Path,
    member: &str,
    dest: &Path,
    max_bytes: u64,
) -> Result<u64, ExtractError> {
    let mut tar = GzDecoder::new(File::open(archive).map_err(|_| ExtractError::Io)?);
    let mut next_name: Option<String> = None;
    loop {
        let mut header = [0u8; BLOCK];
        if !read_block(&mut tar, &mut header)? || header.iter().all(|b| *b == 0) {
            return Err(ExtractError::NotFound);
        }
        let size = octal(&header[124..136]).ok_or(ExtractError::Corrupt)?;
        let name = next_name.take().unwrap_or_else(|| entry_name(&header));
        match header[156] {
            b'L' | b'x' => {
                let record = read_record(&mut tar, size)?;
                next_name = Some(if header[156] == b'L' {
                    record.trim_end_matches('\0').to_owned()
                } else {
                    pax_path(&record).unwrap_or(name)
                });
            }
            b'0' | 0 if name == member => {
                if size > max_bytes {
                    return Err(ExtractError::TooLarge);
                }
                return copy_out(&mut tar, size, dest);
            }
            _ => skip(&mut tar, size)?,
        }
    }
}

fn read_block(tar: &mut impl Read, buf: &mut [u8; BLOCK]) -> Result<bool, ExtractError> {
    match tar.read_exact(buf) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(_) => Err(ExtractError::Corrupt),
    }
}

/// Bytes of padding after `size` bytes of data.
fn padded(size: u64) -> u64 {
    size.div_ceil(BLOCK as u64) * BLOCK as u64
}

fn skip(tar: &mut impl Read, size: u64) -> Result<(), ExtractError> {
    let want = padded(size);
    let copied = io::copy(&mut tar.take(want), &mut io::sink())?;
    if copied == want {
        Ok(())
    } else {
        Err(ExtractError::Corrupt)
    }
}

fn read_record(tar: &mut impl Read, size: u64) -> Result<String, ExtractError> {
    if size > MAX_NAME_RECORD {
        return Err(ExtractError::Corrupt);
    }
    let mut data = vec![0u8; padded(size) as usize];
    tar.read_exact(&mut data)?;
    data.truncate(size as usize);
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn copy_out(tar: &mut impl Read, size: u64, dest: &Path) -> Result<u64, ExtractError> {
    let mut out = open_new(dest).map_err(|_| ExtractError::Io)?;
    let copied = io::copy(&mut tar.take(size), &mut out)?;
    out.sync_all().map_err(|_| ExtractError::Io)?;
    if copied == size {
        Ok(size)
    } else {
        Err(ExtractError::Corrupt)
    }
}

fn open_new(path: &Path) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn entry_name(header: &[u8; BLOCK]) -> String {
    let field = |range: std::ops::Range<usize>| {
        let bytes = &header[range];
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    };
    let name = field(0..100);
    if &header[257..262] == b"ustar" && header[345] != 0 {
        format!("{}/{name}", field(345..500))
    } else {
        name
    }
}

fn octal(field: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(field).ok()?;
    let text = text.trim_matches(|c: char| c == '\0' || c == ' ');
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

/// `path` value from pax records: `<len> path=<value>\n`.
fn pax_path(record: &str) -> Option<String> {
    record.split('\n').find_map(|line| {
        let (_, kv) = line.split_once(' ')?;
        kv.strip_prefix("path=").map(str::to_owned)
    })
}
