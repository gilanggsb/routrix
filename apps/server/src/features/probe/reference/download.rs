use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

use ring::digest::{SHA256, digest};
use serde_json::Value;

use crate::shared::{
    outbound::{OutboundClient, OutboundRequest},
    storage::write_backup,
};

use super::ReferenceError;

pub const DEFAULT_DUBIAS_URL: &str = "https://lm.ikale.io/data/";
pub const JSDMIRROR_DUBIAS_URL: &str = "https://cdn.jsdmirror.com/npm/lmfpd-data@latest/";

pub const BANK_FILENAME: &str = "unified_bank.json";
pub const DETECTOR_FILENAME: &str = "shared_detector.bin";
const BUNDLE_FILENAME: &str = "bundle.json";

const DATA_SCHEMA: &str = "lmfpd-data-v1";
const DETECTOR_SCHEMA: &str = "shared-detector-v2";

const BUNDLE_TIMEOUT: Duration = Duration::from_secs(15);
const PART_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_BUNDLE_BYTES: usize = 4 * 1024 * 1024;
const MAX_PART_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceSource {
    Url(String),
    LocalDir(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadResult {
    pub version: String,
    pub built_at: String,
    pub updated: bool,
}

struct BundleMeta {
    sha256: String,
    built_at: String,
    parts: Vec<String>,
}

/// Ensures reference files (`unified_bank.json` and `shared_detector.bin`) are available.
/// For URL sources, downloads via `OutboundClient`, verifies SHA-256, and writes atomically (0600)
/// into `dir`. Existing files in `dir` are never modified if any step fails.
pub async fn ensure_reference_files(
    client: &OutboundClient,
    source: &ReferenceSource,
    dir: &Path,
) -> Result<DownloadResult, ReferenceError> {
    match source {
        ReferenceSource::LocalDir(local_dir) => ensure_local_dir(local_dir),
        ReferenceSource::Url(base_url) => ensure_remote_bundle(client, base_url, dir).await,
    }
}

fn ensure_local_dir(local_dir: &Path) -> Result<DownloadResult, ReferenceError> {
    let bank_path = local_dir.join(BANK_FILENAME);
    let detector_path = local_dir.join(DETECTOR_FILENAME);
    if !bank_path.is_file() || !detector_path.is_file() {
        return Err(ReferenceError::LocalDirMissing(format!(
            "expected {BANK_FILENAME} and {DETECTOR_FILENAME} in {}",
            local_dir.display()
        )));
    }
    let bank_bytes = fs::read(&bank_path)
        .map_err(|e| ReferenceError::LocalDirMissing(format!("{}: {e}", bank_path.display())))?;
    let bank_json: Value = serde_json::from_slice(&bank_bytes)
        .map_err(|e| ReferenceError::InvalidBundle(format!("invalid {BANK_FILENAME}: {e}")))?;
    let built_at = bank_json
        .get("built_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let detector_bytes = fs::read(&detector_path).map_err(|e| {
        ReferenceError::LocalDirMissing(format!("{}: {e}", detector_path.display()))
    })?;
    let version = sha256_hex(&detector_bytes);
    Ok(DownloadResult {
        version,
        built_at,
        updated: false,
    })
}

async fn ensure_remote_bundle(
    client: &OutboundClient,
    raw_base_url: &str,
    dir: &Path,
) -> Result<DownloadResult, ReferenceError> {
    let base_url = normalize_base_url(raw_base_url);
    let bundle_url = format!("{base_url}{BUNDLE_FILENAME}");
    let bundle_bytes = fetch_bytes(client, &bundle_url, BUNDLE_TIMEOUT, MAX_BUNDLE_BYTES).await?;
    let meta = parse_bundle_meta(&bundle_bytes)?;

    let bank_path = dir.join(BANK_FILENAME);
    let detector_path = dir.join(DETECTOR_FILENAME);
    if is_cached_up_to_date(&bank_path, &detector_path, &meta.sha256) {
        return Ok(DownloadResult {
            version: meta.sha256,
            built_at: meta.built_at,
            updated: false,
        });
    }

    let mut compressed = Vec::new();
    for part in &meta.parts {
        let part_url = format!("{base_url}chunks/{part}");
        let chunk = fetch_bytes(client, &part_url, PART_TIMEOUT, MAX_PART_BYTES)
            .await
            .map_err(|e| match e {
                ReferenceError::DownloadFailed(msg) if msg.contains("HTTP 404") => {
                    ReferenceError::MissingPart(part.clone())
                }
                other => other,
            })?;
        if chunk.is_empty() {
            return Err(ReferenceError::MissingPart(part.clone()));
        }
        compressed.extend_from_slice(&chunk);
    }

    let detector_bytes = decompress_zstd(&compressed)?;
    let actual_sha256 = sha256_hex(&detector_bytes);
    if actual_sha256 != meta.sha256 {
        return Err(ReferenceError::ChecksumMismatch {
            expected: meta.sha256,
            actual: actual_sha256,
        });
    }

    write_backup(&detector_path, &detector_bytes)
        .map_err(|e| ReferenceError::StorageFailed(e.to_string()))?;
    write_backup(&bank_path, &bundle_bytes)
        .map_err(|e| ReferenceError::StorageFailed(e.to_string()))?;

    Ok(DownloadResult {
        version: meta.sha256,
        built_at: meta.built_at,
        updated: true,
    })
}

fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.ends_with('/') {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/")
    }
}

async fn fetch_bytes(
    client: &OutboundClient,
    url: &str,
    timeout: Duration,
    max_bytes: usize,
) -> Result<Vec<u8>, ReferenceError> {
    let req = OutboundRequest::get(url)
        .with_timeout(timeout)
        .with_max_response_bytes(max_bytes);
    let resp = client
        .execute(req)
        .await
        .map_err(|e| ReferenceError::DownloadFailed(format!("{url}: {e}")))?;
    if !resp.status.is_success() {
        return Err(ReferenceError::DownloadFailed(format!(
            "{url}: HTTP {}",
            resp.status.as_u16()
        )));
    }
    Ok(resp.body)
}

fn parse_bundle_meta(bundle_bytes: &[u8]) -> Result<BundleMeta, ReferenceError> {
    let bundle: Value = serde_json::from_slice(bundle_bytes)
        .map_err(|e| ReferenceError::InvalidBundle(format!("invalid JSON: {e}")))?;
    let schema = bundle.get("schema").and_then(Value::as_str).unwrap_or("");
    let detector_schema = bundle
        .get("detector_schema")
        .and_then(Value::as_str)
        .unwrap_or("");
    if schema != DATA_SCHEMA || detector_schema != DETECTOR_SCHEMA {
        return Err(ReferenceError::InvalidBundle(format!(
            "unsupported schema {schema}/{detector_schema}"
        )));
    }
    let built_at = bundle
        .get("built_at")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ReferenceError::InvalidBundle("missing built_at".to_owned()))?
        .to_owned();
    let models_ok = bundle
        .get("models")
        .and_then(Value::as_array)
        .is_some_and(|m| !m.is_empty());
    if !models_ok {
        return Err(ReferenceError::InvalidBundle(
            "missing models list".to_owned(),
        ));
    }

    let file = bundle
        .get("files")
        .and_then(|f| f.get(DETECTOR_FILENAME))
        .ok_or_else(|| ReferenceError::InvalidBundle("missing detector metadata".to_owned()))?;
    let sha256 = file
        .get("sha256")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| ReferenceError::InvalidBundle("invalid detector sha256".to_owned()))?;
    let parts_arr = file
        .get("parts")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| ReferenceError::InvalidBundle("missing detector parts".to_owned()))?;
    let mut parts = Vec::with_capacity(parts_arr.len());
    for item in parts_arr {
        let part = item
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains("..") && !s.starts_with('/'))
            .ok_or_else(|| {
                ReferenceError::InvalidBundle("invalid detector part name".to_owned())
            })?;
        parts.push(part.to_owned());
    }

    Ok(BundleMeta {
        sha256,
        built_at,
        parts,
    })
}

fn is_cached_up_to_date(bank_path: &Path, detector_path: &Path, expected_sha256: &str) -> bool {
    if !bank_path.is_file() || !detector_path.is_file() {
        return false;
    }
    let Ok(detector_bytes) = fs::read(detector_path) else {
        return false;
    };
    if sha256_hex(&detector_bytes) != expected_sha256 {
        return false;
    }
    fs::read(bank_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some()
}

fn decompress_zstd(compressed: &[u8]) -> Result<Vec<u8>, ReferenceError> {
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(compressed)
        .map_err(|e| ReferenceError::DecompressFailed(e.to_string()))?;
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| ReferenceError::DecompressFailed(e.to_string()))?;
    Ok(out)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = digest(&SHA256, bytes);
    let mut out = String::with_capacity(digest.as_ref().len() * 2);
    for b in digest.as_ref() {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use std::{
        net::{IpAddr, Ipv4Addr},
        sync::{Arc, Mutex},
    };

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use crate::shared::outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver};

    use super::*;

    fn zstd_raw_frame(payload: &[u8]) -> Vec<u8> {
        let len = payload.len() as u32;
        assert!(len < (1 << 21));
        let block_header = (len << 3) | 1;
        let bh_bytes = block_header.to_le_bytes();
        let mut frame = Vec::with_capacity(9 + payload.len());
        frame.extend_from_slice(&[0x28, 0xB5, 0x2F, 0xFD]);
        frame.push(0x00);
        frame.push(0x00);
        frame.extend_from_slice(&bh_bytes[..3]);
        frame.extend_from_slice(payload);
        frame
    }

    fn http_response(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let mut out = head.into_bytes();
        out.extend_from_slice(body);
        out
    }

    async fn spawn_http_script_server(
        responses: Vec<Vec<u8>>,
    ) -> (u16, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_clone = Arc::clone(&captured);
        let handle = tokio::spawn(async move {
            for response in responses {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                captured_clone
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).to_string());
                let _ = socket.write_all(&response).await;
                let _ = socket.shutdown().await;
            }
        });
        (port, captured, handle)
    }

    fn test_client(port: u16) -> OutboundClient {
        let resolver = Arc::new(StaticDnsResolver::new(vec![(
            "ref.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]));
        OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![port],
        )
    }

    fn sample_bundle(sha256: &str, parts: &[&str]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schema": "lmfpd-data-v1",
            "detector_schema": "shared-detector-v2",
            "built_at": "2026-12-30T00:00:00Z",
            "models": [
                {
                    "id": "gpt-4o",
                    "display_name": "GPT-4o",
                    "family": "gpt-4",
                    "family_name": "GPT-4",
                    "response_count": 10
                }
            ],
            "files": {
                "shared_detector.bin": {
                    "sha256": sha256,
                    "parts": parts
                }
            }
        }))
        .unwrap()
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-probe-ref-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn download_verifies_sha_writes_files_and_skips_when_cached() {
        let detector_bytes = b"fake-detector-binary-payload";
        let sha = sha256_hex(detector_bytes);
        let bundle = sample_bundle(&sha, &["part-0.zst"]);
        let part = zstd_raw_frame(detector_bytes);

        let (port, hits, server) = spawn_http_script_server(vec![
            http_response("200 OK", "application/json", &bundle),
            http_response("200 OK", "application/octet-stream", &part),
            http_response("200 OK", "application/json", &bundle),
        ])
        .await;

        let dir = temp_dir("ok");
        let client = test_client(port);
        let source = ReferenceSource::Url(format!("http://ref.example:{port}/data/"));

        let first = ensure_reference_files(&client, &source, &dir)
            .await
            .unwrap();
        assert!(first.updated);
        assert_eq!(first.version, sha);
        assert_eq!(
            fs::read(dir.join(DETECTOR_FILENAME)).unwrap(),
            detector_bytes
        );
        assert_eq!(fs::read(dir.join(BANK_FILENAME)).unwrap(), bundle);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join(DETECTOR_FILENAME))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        let second = ensure_reference_files(&client, &source, &dir)
            .await
            .unwrap();
        assert!(!second.updated);
        assert_eq!(hits.lock().unwrap().len(), 3);

        server.await.unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn checksum_mismatch_preserves_existing_data() {
        let dir = temp_dir("bad-sha");
        fs::write(dir.join(DETECTOR_FILENAME), b"old-detector").unwrap();
        fs::write(dir.join(BANK_FILENAME), b"old-bank").unwrap();

        let bad_sha = "0".repeat(64);
        let bundle = sample_bundle(&bad_sha, &["part-0.zst"]);
        let part = zstd_raw_frame(b"tampered-detector");

        let (port, _, server) = spawn_http_script_server(vec![
            http_response("200 OK", "application/json", &bundle),
            http_response("200 OK", "application/octet-stream", &part),
        ])
        .await;

        let client = test_client(port);
        let source = ReferenceSource::Url(format!("http://ref.example:{port}/data/"));
        let err = ensure_reference_files(&client, &source, &dir)
            .await
            .unwrap_err();
        assert!(matches!(err, ReferenceError::ChecksumMismatch { .. }));
        assert_eq!(
            fs::read(dir.join(DETECTOR_FILENAME)).unwrap(),
            b"old-detector"
        );
        assert_eq!(fs::read(dir.join(BANK_FILENAME)).unwrap(), b"old-bank");

        server.await.unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn missing_part_preserves_existing_data() {
        let dir = temp_dir("missing-part");
        fs::write(dir.join(DETECTOR_FILENAME), b"old-detector").unwrap();
        fs::write(dir.join(BANK_FILENAME), b"old-bank").unwrap();

        let sha = "a".repeat(64);
        let bundle = sample_bundle(&sha, &["part-0.zst"]);

        let (port, _, server) = spawn_http_script_server(vec![
            http_response("200 OK", "application/json", &bundle),
            http_response("404 Not Found", "text/plain", b"not found"),
        ])
        .await;

        let client = test_client(port);
        let source = ReferenceSource::Url(format!("http://ref.example:{port}/data/"));
        let err = ensure_reference_files(&client, &source, &dir)
            .await
            .unwrap_err();
        assert!(matches!(err, ReferenceError::MissingPart(ref p) if p == "part-0.zst"));
        assert_eq!(
            fs::read(dir.join(DETECTOR_FILENAME)).unwrap(),
            b"old-detector"
        );
        assert_eq!(fs::read(dir.join(BANK_FILENAME)).unwrap(), b"old-bank");

        server.await.unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn local_dir_missing_files_returns_clear_error() {
        let dir = temp_dir("empty-local");
        let client = test_client(1);
        let err = ensure_reference_files(&client, &ReferenceSource::LocalDir(dir.clone()), &dir)
            .await
            .unwrap_err();
        assert!(matches!(err, ReferenceError::LocalDirMissing(_)));
        let _ = fs::remove_dir_all(&dir);
    }
}
