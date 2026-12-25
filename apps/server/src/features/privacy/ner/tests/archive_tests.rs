//! The tgz reader: takes one member out, ignores the rest.

use std::io::Write;

use flate2::{Compression, write::GzEncoder};

use super::{
    super::archive::{ExtractError, extract_member},
    server::temp_dir,
};

fn header(name: &str, size: usize, kind: u8) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    let octal = format!("{size:011o}\0");
    h[124..136].copy_from_slice(octal.as_bytes());
    h[156] = kind;
    h
}

fn entry(name: &str, kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = header(name, data.len(), kind).to_vec();
    out.extend_from_slice(data);
    out.resize(out.len().div_ceil(512) * 512, 0);
    out
}

pub(super) fn tgz(entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
    let mut tar: Vec<u8> = entries
        .iter()
        .flat_map(|(n, k, d)| entry(n, *k, d))
        .collect();
    tar.extend_from_slice(&[0u8; 1024]);
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    gz.write_all(&tar).unwrap();
    gz.finish().unwrap()
}

#[test]
fn extracts_only_the_named_regular_file() {
    let dir = temp_dir("archive-ok");
    let archive = dir.join("a.tgz");
    let data = tgz(&[
        ("pkg/lib/", b'5', b""),
        ("pkg/lib/libx.so", b'2', b""),
        ("pkg/lib/libx.so.1", b'0', b"LIBRARY-BYTES"),
        ("pkg/readme", b'0', b"other"),
    ]);
    std::fs::write(&archive, data).unwrap();
    let out = dir.join("libx.so.1");
    let size = extract_member(&archive, "pkg/lib/libx.so.1", &out, 1024).unwrap();
    assert_eq!(size, 13);
    assert_eq!(std::fs::read(&out).unwrap(), b"LIBRARY-BYTES");
}

#[test]
fn missing_member_symlink_and_oversize_are_errors() {
    let dir = temp_dir("archive-err");
    let archive = dir.join("a.tgz");
    std::fs::write(
        &archive,
        tgz(&[
            ("pkg/lib/libx.so", b'2', b""),
            ("pkg/big", b'0', &[7u8; 600]),
        ]),
    )
    .unwrap();
    let out = dir.join("out");
    let extract = |m: &str, max: u64| extract_member(&archive, m, &out, max);
    assert_eq!(extract("pkg/nope", 1024), Err(ExtractError::NotFound));
    // A symlink entry is never taken as a file.
    assert_eq!(
        extract("pkg/lib/libx.so", 1024),
        Err(ExtractError::NotFound)
    );
    assert_eq!(extract("pkg/big", 100), Err(ExtractError::TooLarge));
    assert!(!out.exists());
}
