//! The pinned download manifest: one versioned list of everything NER needs.
//!
//! Every file has a fixed URL, an exact size and a SHA-256. Bump `VERSION` when any entry
//! changes: an installed copy with another version shows as "update available". Nothing
//! outside this list is ever downloaded, and a redirect may only go to a listed host.

/// Manifest version stored next to the installed files.
pub const VERSION: &str = "1";
/// Version of the ONNX Runtime C API the engine crate (T5) needs.
pub const ENGINE_API: u32 = 20;
pub const MODEL_NAME: &str = "knowledgator/gliner-pii-base-v1.0 (int8)";
pub const MODEL_LICENSE: &str = "Apache-2.0";

const HF_REVISION: &str = "5401231a6168725c3e8c7255a8992d6160db4f3d";
const HF_BASE: &str = "https://huggingface.co/knowledgator/gliner-pii-base-v1.0/resolve";
const ORT_BASE: &str = "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1";
/// Largest runtime library taken out of an archive (the real ones are 14 to 26 MB).
const MAX_LIB_BYTES: u64 = 64 * 1024 * 1024;

/// Hosts a Hugging Face file may come from, including its CDN (a subdomain also passes).
pub const HF_HOSTS: &[&str] = &["huggingface.co", "hf.co"];
/// Hosts a GitHub release asset may come from.
pub const GITHUB_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// One tar member to take out of a downloaded `.tgz`.
#[derive(Debug, Clone)]
pub struct Extract {
    /// Exact path of the member inside the archive.
    pub member: String,
    pub max_bytes: u64,
    /// Lowercase hex SHA-256 of the extracted file. The engine checks it again before it loads
    /// the library, because loading a native library runs its code.
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct Asset {
    /// File name in the install directory (without the `.part` suffix).
    pub name: String,
    pub url: String,
    /// Exact size of the download. A longer body is cut off and fails the install.
    pub size: u64,
    /// Lowercase hex SHA-256 of the download (the archive, when `extract` is set).
    pub sha256: String,
    pub extract: Option<Extract>,
    pub hosts: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub version: String,
    pub engine_api: u32,
    pub assets: Vec<Asset>,
}

impl Asset {
    /// SHA-256 of the file as it sits in the install directory.
    pub fn file_sha256(&self) -> &str {
        self.extract.as_ref().map_or(&self.sha256, |e| &e.sha256)
    }
}

impl Manifest {
    pub fn total_bytes(&self) -> u64 {
        self.assets.iter().map(|a| a.size).sum()
    }

    /// The manifest for this machine, or the reason NER is unavailable.
    pub fn for_current_platform() -> Result<Self, String> {
        let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => "osx-arm64",
            ("linux", "x86_64") => "linux-x64",
            ("linux", "aarch64") => "linux-aarch64",
            (os, arch) => {
                return Err(format!(
                    "No ONNX Runtime build is pinned for {os} {arch}. Name and address detection is not available here."
                ));
            }
        };
        Self::for_platform(platform)
            .ok_or_else(|| format!("No ONNX Runtime build is pinned for {platform}."))
    }

    pub fn for_platform(platform: &str) -> Option<Self> {
        let (sha256, size, member, lib, lib_sha256) = ort_entry(platform)?;
        let hf = |file: &str, sha256: &str, size: u64, name: &str| Asset {
            name: name.to_owned(),
            url: format!("{HF_BASE}/{HF_REVISION}/{file}"),
            size,
            sha256: sha256.to_owned(),
            extract: None,
            hosts: strings(HF_HOSTS),
        };
        let archive = format!("onnxruntime-{platform}-1.20.1");
        Some(Self {
            version: VERSION.to_owned(),
            engine_api: ENGINE_API,
            assets: vec![
                hf(
                    "onnx/model_quint8.onnx",
                    "0514c8fd86d0513ce5351a3267f132b57d5bcd8f99a90d43cde1228092881d19",
                    196_757_174,
                    "model.onnx",
                ),
                hf(
                    "tokenizer.json",
                    "ee028763434d18611c1c36356ea1d050e90a9fa94ede57fac48b39f85f818ad1",
                    8_649_232,
                    "tokenizer.json",
                ),
                Asset {
                    name: lib.to_owned(),
                    url: format!("{ORT_BASE}/{archive}.tgz"),
                    size,
                    sha256: sha256.to_owned(),
                    extract: Some(Extract {
                        member: format!("{archive}/lib/{member}"),
                        max_bytes: MAX_LIB_BYTES,
                        sha256: lib_sha256.to_owned(),
                    }),
                    hosts: strings(GITHUB_HOSTS),
                },
            ],
        })
    }
}

type OrtEntry = (&'static str, u64, &'static str, &'static str, &'static str);

/// `(archive sha256, archive size, member name in lib/, installed file name, library sha256)`.
fn ort_entry(platform: &str) -> Option<OrtEntry> {
    Some(match platform {
        "osx-arm64" => (
            "b678fc3c2354c771fea4fba420edeccfba205140088334df801e7fc40e83a57a",
            7_878_242,
            "libonnxruntime.1.20.1.dylib",
            "libonnxruntime.1.20.1.dylib",
            "530cdb5a0de774677d369a83ec8912b0242e9769acd12d34b61412ee6ae368ae",
        ),
        "linux-x64" => (
            "67db4dc1561f1e3fd42e619575c82c601ef89849afc7ea85a003abbac1a1a105",
            6_191_581,
            "libonnxruntime.so.1.20.1",
            "libonnxruntime.so.1.20.1",
            "a5faaf78a37590d3fe640f887620e74f6022d34550172b91ad2131bf0ad77d64",
        ),
        "linux-aarch64" => (
            "ae4fedbdc8c18d688c01306b4b50c63de3445cdf2dbd720e01a2fa3810b8106a",
            5_366_376,
            "libonnxruntime.so.1.20.1",
            "libonnxruntime.so.1.20.1",
            "f8407a59e7e4c4dddf3b6e01198a24444aa66ac4ad93b4b4284b6e98d1f938b1",
        ),
        _ => return None,
    })
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}
